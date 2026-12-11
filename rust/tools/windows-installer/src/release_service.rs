//! Windows update use case: manual check, evaluation and verified download.
//!
//! Network implementation is injected by the platform composition
//! root; no implicit polling, installation, or global mutable state.
use crate::{
    InstalledIdentity,
    release_feed::{self, WindowsCandidate},
};
use std::path::Path;

/// External GitHub transport contract. The infrastructure implementation
/// enforces HTTPS hosts, size caps, and certificate verification.
pub trait ReleaseTransport {
    /// Fetch metadata without exceeding the caller's configured byte cap.
    ///
    /// # Errors
    /// Invalid URL, network error or oversized response.
    fn get(&self, url: &str, max_bytes: usize) -> Result<Option<Vec<u8>>, String>;

    /// Stage a new, exactly verified file; never overwrite existing files.
    ///
    /// # Errors
    /// Untrusted download, existing file, I/O or integrity error.
    fn download(&self, candidate: &WindowsCandidate, path: &Path) -> Result<(), String>;
}

pub struct WindowsUpdateService<T> {
    transport: T,
}

impl<T: ReleaseTransport> WindowsUpdateService<T> {
    #[must_use]
    pub const fn new(transport: T) -> Self {
        Self { transport }
    }

    /// Check only the installed Stable/Nightly channel. No download of Setup.
    ///
    /// # Errors
    /// Untrusted metadata, incorrect signed release, network or identity error.
    pub fn check(&self, installed: &InstalledIdentity) -> Result<Option<WindowsCandidate>, String> {
        let endpoint = release_feed::endpoint(&installed.channel)?;
        let release = self
            .transport
            .get(endpoint, release_feed::MAX_RELEASE_JSON)?;
        let Some(release) = release else {
            return Ok(None);
        };
        let url = release_feed::manifest_url(&release, installed)?;
        let manifest = self.transport.get(&url, release_feed::MAX_MANIFEST_JSON)?;
        let Some(manifest) = manifest else {
            return Err("Published release manifest is missing".into());
        };
        release_feed::evaluate(&release, &manifest, installed)
    }

    /// Download the user-selected setup to a new file, and verify it again.
    ///
    /// # Errors
    /// Installer download is missing or fails exact size and SHA-256 checks.
    pub fn download(&self, candidate: &WindowsCandidate, location: &Path) -> Result<(), String> {
        self.transport.download(candidate, location)?;
        match candidate.verify_download(location) {
            Ok(()) => Ok(()),
            Err(error) => {
                // Transport guarantees a freshly created destination, so
                // this failed final check cannot delete a pre-existing file.
                let _ = std::fs::remove_file(location);
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PRODUCT, TARGET};
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use std::{
        collections::BTreeMap,
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    struct MockTransport {
        responses: BTreeMap<String, Vec<u8>>,
        download: Vec<u8>,
    }

    impl ReleaseTransport for MockTransport {
        fn get(&self, url: &str, _max: usize) -> Result<Option<Vec<u8>>, String> {
            Ok(self.responses.get(url).cloned())
        }
        fn download(&self, _candidate: &WindowsCandidate, path: &Path) -> Result<(), String> {
            fs::write(path, &self.download).map_err(|error| error.to_string())
        }
    }

    fn digest(bytes: &[u8]) -> String {
        format!("{:x}", Sha256::digest(bytes))
    }

    fn fixture(bytes: &[u8]) -> Result<(MockTransport, InstalledIdentity), String> {
        let repo = "https://github.com/KobaProduction/IrisLiveSTT/releases/download/nightly/";
        let apk = "IrisLiveSTT-nightly-1.1.1.3-android.apk".to_owned();
        let core = "IrisLiveSTT-nightly-1.1.1.3-android-core.apk".to_owned();
        let setup = "IrisLiveSTT-nightly-1.1.1.3-windows-x64-setup.exe".to_owned();
        let filehash = digest(bytes);
        let mut packages = serde_json::Map::new();
        for (key, name, code) in [
            ("android", apk, Some(1090)),
            ("android-core", core, Some(1090)),
            ("windows-x86_64", setup, None),
        ] {
            let mut item = json!({"name":name,"size":bytes.len(),"sha256":filehash});
            if let Some(value) = code {
                item["version_code"] = json!(value);
            }
            packages.insert(key.into(), item);
        }
        let manifest = json!({
            "schema":3,"version":"1.1.1","channel":"nightly",
            "sequence":45,"commit":"b".repeat(40),"packages":packages
        });
        let manifest_bytes = serde_json::to_vec(&manifest).map_err(|e| e.to_string())?;
        let mut assets = Vec::new();
        for pkg in manifest["packages"]
            .as_object()
            .ok_or("Missing packages")?
            .values()
        {
            let name = pkg["name"].as_str().ok_or("Missing package name")?;
            assets.push(json!({
                "name":name,"size":bytes.len(),"digest":format!("sha256:{filehash}"),
                "state":"uploaded","browser_download_url":format!("{repo}{name}")
            }));
        }
        assets.push(json!({
            "name":"release-manifest.json","size":manifest_bytes.len(),
            "digest":format!("sha256:{}",digest(&manifest_bytes)),
            "state":"uploaded","browser_download_url":format!("{repo}release-manifest.json")
        }));
        let release: Value = json!({
            "tag_name":"nightly","prerelease":true,"draft":false,"assets":assets
        });
        let release_bytes = serde_json::to_vec(&release).map_err(|e| e.to_string())?;
        let mut responses = BTreeMap::new();
        responses.insert(release_feed::NIGHTLY_API.into(), release_bytes);
        responses.insert(format!("{repo}release-manifest.json"), manifest_bytes);
        let installed = InstalledIdentity {
            schema: 1,
            product: PRODUCT.into(),
            target: TARGET.into(),
            channel: "nightly".into(),
            version: "1.1.1".into(),
            sequence: 44,
            revision: 2,
            commit: "a".repeat(40),
        };
        Ok((
            MockTransport {
                responses,
                download: bytes.to_vec(),
            },
            installed,
        ))
    }

    #[test]
    fn manual_check_and_exact_download_verify_both_stages() -> Result<(), String> {
        let bytes = b"Original signed setup test bytes";
        let (transport, installed) = fixture(bytes)?;
        let client = WindowsUpdateService::new(transport);
        let candidate = client.check(&installed)?.ok_or("Expected newer build")?;
        assert_eq!(candidate.sequence, 45);
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let path = std::env::temp_dir().join(format!("iris-release-check-{time}.exe"));
        let result = client.download(&candidate, &path);
        let _ = fs::remove_file(path);
        result
    }

    #[test]
    fn corrupted_setup_never_passes_the_last_integrity_gate() -> Result<(), String> {
        let bytes = b"Actual signed installer";
        let (mut transport, installed) = fixture(bytes)?;
        transport.download = b"Corrupted downloaded installer".to_vec();
        let client = WindowsUpdateService::new(transport);
        let candidate = client.check(&installed)?.ok_or("Expected newer build")?;
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let path = std::env::temp_dir().join(format!("iris-release-check-bad-{time}.exe"));
        let result = client.download(&candidate, &path);
        assert!(result.is_err());
        assert!(!path.exists(), "Invalid setup remained in the staging path");
        Ok(())
    }
}
