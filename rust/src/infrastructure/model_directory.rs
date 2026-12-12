use iris_live_stt_application::{ModelDescriptor, PortError};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_ASR: u64 = 128 * 1024 * 1024;
const MAX_VAD: u64 = 32 * 1024 * 1024;
const MAX_MODELS: usize = 32;
type ModelFilePair = (Vec<u8>, Vec<u8>);

#[derive(Clone, Debug)]
pub struct ModelDirectory {
    root: PathBuf,
    fallback: Option<PathBuf>,
}

impl ModelDirectory {
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            root: path.into(),
            fallback: None,
        }
    }

    /// Use checked read-only bundled packs while keeping imported user
    /// models and writable settings under the caller's primary directory.
    #[must_use]
    pub fn with_fallback(mut self, bundled: impl Into<PathBuf>) -> Self {
        self.fallback = Some(bundled.into());
        self
    }

    /// # Errors
    /// The directories are inaccessible, contain symlinks or too many models.
    pub fn list(&self) -> Result<Vec<ModelDescriptor>, PortError> {
        let mut collected = BTreeMap::new();
        if let Some(bundled) = self.fallback.as_deref() {
            for model in list_dir(bundled)? {
                collected.insert(model.id.clone(), model);
            }
        }
        for model in list_dir(&self.root)? {
            collected.insert(model.id.clone(), model);
        }
        if collected.len() > MAX_MODELS {
            return Err(PortError::new("Too many model files"));
        }
        Ok(collected.into_values().collect())
    }

    /// Imports a local TZF2/TZF3 model or Silero VAD without replacing any
    /// existing user model. Temporary copies are verified before renaming.
    /// # Errors
    /// Invalid/symlinked source, oversized pack, unsafe name, collision or I/O.
    pub fn import_file(&self, source: &Path) -> Result<String, PortError> {
        let name = source
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| PortError::new("Invalid model filename"))?;
        let model = name.strip_suffix(".tzf");
        let max = if name == "silero_vad.onnx" {
            MAX_VAD
        } else {
            MAX_ASR
        };
        if (model.is_none_or(|id| !valid_id(id))) && name != "silero_vad.onnx" {
            return Err(PortError::new("Select a .tzf pack or silero_vad.onnx"));
        }
        let info = fs::symlink_metadata(source).map_err(port_error)?;
        if !info.file_type().is_file() || info.len() < 4 || info.len() > max {
            return Err(PortError::new("Invalid, oversized or symlinked model file"));
        }
        fs::create_dir_all(&self.root).map_err(port_error)?;
        if fs::symlink_metadata(&self.root)
            .map_err(port_error)?
            .file_type()
            .is_symlink()
        {
            return Err(PortError::new("Model directory cannot be a symlink"));
        }
        let dest = self.root.join(name);
        if fs::symlink_metadata(&dest).is_ok() {
            return Err(PortError::new("Model exists; import will not replace it"));
        }
        let temp = self.unique_temp()?;
        let result = Self::copy_verified(source, &temp, max, model.is_some());
        if result.is_err() {
            let _ = fs::remove_file(&temp);
            return result.map(|()| name.to_owned());
        }
        let moved = fs::rename(&temp, &dest).map_err(port_error);
        if moved.is_err() {
            let _ = fs::remove_file(&temp);
        }
        moved.map(|()| name.to_owned())
    }

    /// Atomically installs an upstream model only after complete streamed
    /// size/container/SHA-256 verification. Does not replace user models.
    ///
    /// # Errors
    /// Invalid pack, hash mismatch, decompression/I/O error or occupied path.
    #[cfg(feature = "github-updates")]
    pub fn install_verified_stream(
        &self,
        id: &str,
        reader: impl Read,
        expected_size: u64,
        expected_sha: &str,
        on_progress: impl FnMut(u64),
    ) -> Result<String, PortError> {
        if !valid_id(id) || !(4..=MAX_ASR).contains(&expected_size) {
            return Err(PortError::new("Invalid remote model metadata"));
        }
        fs::create_dir_all(&self.root).map_err(port_error)?;
        let info = fs::symlink_metadata(&self.root).map_err(port_error)?;
        if !info.is_dir() || info.file_type().is_symlink() {
            return Err(PortError::new("Unsafe model destination directory"));
        }
        let name = format!("{id}.tzf");
        let destination = self.root.join(&name);
        if fs::symlink_metadata(&destination).is_ok() {
            return Err(PortError::new("The selected model is already installed"));
        }
        let temporary = self.unique_temp()?;
        let result = Self::write_verified_stream(
            reader,
            &temporary,
            expected_size,
            expected_sha,
            on_progress,
        );
        if let Err(error) = result {
            let _ = fs::remove_file(&temporary);
            return Err(error);
        }
        // Linking within the same directory creates the final name
        // atomically without overwriting a concurrent user import.
        let installed = fs::hard_link(&temporary, &destination).map_err(port_error);
        let _ = fs::remove_file(&temporary);
        installed.map(|()| name)
    }

    #[cfg(feature = "github-updates")]
    fn write_verified_stream(
        mut reader: impl Read,
        temporary: &Path,
        expected_size: u64,
        expected_sha: &str,
        mut on_progress: impl FnMut(u64),
    ) -> Result<(), PortError> {
        use sha2::{Digest, Sha256};
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(temporary)
            .map_err(port_error)?;
        let mut digest = Sha256::new();
        let mut prefix = [0; 4];
        reader.read_exact(&mut prefix).map_err(port_error)?;
        if !matches!(&prefix, b"TZF2" | b"TZF3") {
            return Err(PortError::new("Unsupported downloaded model format"));
        }
        output.write_all(&prefix).map_err(port_error)?;
        digest.update(prefix);
        let mut bytes = 4_u64;
        let mut buffer = [0_u8; 16384];
        loop {
            let read = reader.read(&mut buffer).map_err(port_error)?;
            if read == 0 {
                break;
            }
            bytes = bytes.saturating_add(u64::try_from(read).map_err(port_error)?);
            if bytes > expected_size {
                return Err(PortError::new("Downloaded model exceeds pinned size"));
            }
            output.write_all(&buffer[..read]).map_err(port_error)?;
            digest.update(&buffer[..read]);
            on_progress(bytes);
        }
        if bytes != expected_size || format!("{:x}", digest.finalize()) != expected_sha {
            return Err(PortError::new("Downloaded model checksum/size mismatch"));
        }
        output.sync_all().map_err(port_error)
    }

    fn unique_temp(&self) -> Result<PathBuf, PortError> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(port_error)?
            .as_nanos();
        Ok(self
            .root
            .join(format!(".iris-import-{}-{nanos}.part", std::process::id())))
    }

    fn copy_verified(source: &Path, temp: &Path, max: u64, tzf: bool) -> Result<(), PortError> {
        let mut input = File::open(source).map_err(port_error)?;
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(temp)
            .map_err(port_error)?;
        let mut magic = [0u8; 4];
        input.read_exact(&mut magic).map_err(port_error)?;
        if tzf && !matches!(&magic, b"TZF2" | b"TZF3") {
            return Err(PortError::new("Unsupported model container magic"));
        }
        output.write_all(&magic).map_err(port_error)?;
        let copied = std::io::copy(&mut input.take(max), &mut output).map_err(port_error)?;
        if copied.saturating_add(4) > max {
            return Err(PortError::new("Model file exceeds size limit"));
        }
        output.sync_all().map_err(port_error)
    }

    /// # Errors
    /// The model is missing, oversized, or points outside the model folder.
    pub fn read(&self, id: &str) -> Result<ModelFilePair, PortError> {
        if !valid_id(id) {
            return Err(PortError::new("Invalid model ID"));
        }
        let asr = bounded_read(&self.select_path(&format!("{id}.tzf")), MAX_ASR)?;
        let vad = bounded_read(&self.select_path("silero_vad.onnx"), MAX_VAD)?;
        Ok((asr, vad))
    }

    fn select_path(&self, name: &str) -> PathBuf {
        let user = self.root.join(name);
        if fs::symlink_metadata(&user).is_ok() {
            return user;
        }
        self.fallback
            .as_ref()
            .map_or_else(|| user.clone(), |bundled| bundled.join(name))
    }
}

fn list_dir(root: &Path) -> Result<Vec<ModelDescriptor>, PortError> {
    let dir = match fs::symlink_metadata(root) {
        Ok(info) => info,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(port_error(error)),
    };
    if dir.file_type().is_symlink() || !dir.is_dir() {
        return Err(PortError::new("Unsafe model directory type"));
    }
    let mut models = Vec::new();
    for entry in fs::read_dir(root).map_err(port_error)? {
        let entry = entry.map_err(port_error)?;
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "tzf") {
            continue;
        }
        let kind = fs::symlink_metadata(&path).map_err(port_error)?.file_type();
        if kind.is_symlink() {
            return Err(PortError::new("Model symlinks are not allowed"));
        }
        if !kind.is_file() {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        if !valid_id(name) {
            continue;
        }
        models.push(ModelDescriptor {
            id: name.to_owned(),
            label: name.to_owned(),
            languages: Vec::new(),
        });
        if models.len() > MAX_MODELS {
            return Err(PortError::new("Too many model files"));
        }
    }
    Ok(models)
}

fn bounded_read(path: &Path, max: u64) -> Result<Vec<u8>, PortError> {
    let info = fs::symlink_metadata(path).map_err(port_error)?;
    if !info.is_file() || info.file_type().is_symlink() || info.len() == 0 || info.len() > max {
        return Err(PortError::new("Invalid or oversized model file"));
    }
    fs::read(path).map_err(port_error)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        && id != "."
        && id != ".."
}

pub fn port_error(error: impl std::fmt::Display) -> PortError {
    PortError::new(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{ModelDirectory, valid_id};
    use std::path::PathBuf;

    #[test]
    fn prevents_model_path_traversal() {
        for id in [
            "../escape",
            "../../etc/shadow",
            "",
            "bad/name",
            "bad\\name",
            "..",
            ".",
        ] {
            assert!(!valid_id(id));
        }
        assert!(valid_id("en-ru-uk"));
        assert!(ModelDirectory::new("unused").read("../escape").is_err());
    }

    #[test]
    fn import_rejects_bad_formats_and_existing_models() -> Result<(), String> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        let root = std::env::temp_dir().join(format!("iris-import-{}-{nonce}", std::process::id()));
        let input = root.join("in");
        let output = root.join("out");
        std::fs::create_dir_all(&input).map_err(|error| error.to_string())?;
        let source = input.join("en-ru-uk.tzf");
        std::fs::write(&source, b"WRONG not a valid tinyasr pack")
            .map_err(|error| error.to_string())?;
        let models = ModelDirectory::new(&output);
        assert!(models.import_file(&source).is_err());
        std::fs::write(&source, b"TZF3 fake test header").map_err(|error| error.to_string())?;
        assert_eq!(
            models.import_file(&source).map_err(|error| error.detail)?,
            "en-ru-uk.tzf"
        );
        assert_eq!(models.list().map_err(|error| error.detail)?.len(), 1);
        assert!(models.import_file(&source).is_err());
        std::fs::remove_dir_all(&root).map_err(|error| error.to_string())
    }

    #[test]
    fn bundled_models_remain_readable_without_overwriting_user_imports() -> Result<(), String> {
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("iris-bundled-models-{}-{time}", std::process::id()));
        let bundled = root.join("installed");
        let writable = root.join("user");
        std::fs::create_dir_all(&bundled).map_err(|error| error.to_string())?;
        std::fs::create_dir_all(&writable).map_err(|error| error.to_string())?;
        std::fs::write(bundled.join("en-ru-uk.tzf"), b"TZF3 bundled pack")
            .map_err(|error| error.to_string())?;
        std::fs::write(bundled.join("silero_vad.onnx"), b"bundled VAD")
            .map_err(|error| error.to_string())?;
        let models = ModelDirectory::new(&writable).with_fallback(&bundled);
        assert_eq!(models.list().map_err(|error| error.detail)?.len(), 1);
        assert_eq!(
            models.read("en-ru-uk").map_err(|error| error.detail)?.0,
            b"TZF3 bundled pack"
        );
        std::fs::write(writable.join("en-ru-uk.tzf"), b"TZF3 imported pack")
            .map_err(|error| error.to_string())?;
        assert_eq!(models.list().map_err(|error| error.detail)?.len(), 1);
        let (asr, vad) = models.read("en-ru-uk").map_err(|error| error.detail)?;
        assert_eq!(asr, b"TZF3 imported pack");
        assert_eq!(vad, b"bundled VAD");
        std::fs::remove_dir_all(&root).map_err(|error| error.to_string())
    }

    #[cfg(feature = "github-updates")]
    #[test]
    fn verified_download_is_atomic_and_refuses_mismatches_and_collisions() -> Result<(), String> {
        use sha2::{Digest, Sha256};
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "iris-model-download-test-{}-{now}",
            std::process::id()
        ));
        let models = ModelDirectory::new(&root);
        let source = b"TZF3 verified model fixture";
        let sha = format!("{:x}", Sha256::digest(source));
        let size = u64::try_from(source.len()).map_err(|error| error.to_string())?;
        let mut progressed = 0;
        assert_eq!(
            models
                .install_verified_stream("first", &source[..], size, &sha, |n| progressed = n)
                .map_err(|error| error.detail)?,
            "first.tzf"
        );
        assert_eq!(progressed, size);
        assert_eq!(
            std::fs::read(root.join("first.tzf")).map_err(|error| error.to_string())?,
            source
        );
        assert!(
            models
                .install_verified_stream("first", &source[..], size, &sha, |_| {})
                .is_err()
        );
        assert!(
            models
                .install_verified_stream("bad-hash", &source[..], size, &"0".repeat(64), |_| {})
                .is_err()
        );
        assert!(
            models
                .install_verified_stream("bad-size", &source[..], size - 1, &sha, |_| {})
                .is_err()
        );
        assert!(
            models
                .install_verified_stream("bad-magic", &b"BAD! bad format"[..], 15, &sha, |_| {})
                .is_err()
        );
        assert_eq!(
            std::fs::read_dir(&root)
                .map_err(|error| error.to_string())?
                .count(),
            1
        );
        std::fs::remove_dir_all(root).map_err(|error| error.to_string())
    }

    #[test]
    fn absent_model_folder_is_an_empty_catalog() -> Result<(), String> {
        let path = PathBuf::from("/nonexistent/iris-live-stt-models-fixture-872178");
        if path.exists() {
            return Err("Fixture path unexpectedly exists".into());
        }
        let models = ModelDirectory::new(path)
            .list()
            .map_err(|error| error.detail)?;
        assert!(models.is_empty());
        Ok(())
    }
}
