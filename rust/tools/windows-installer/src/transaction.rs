//! Crash-recoverable, service-free Windows Setup file transaction.
//!
//! All platform elevation, product directory selection and registry writes
//! remain in NSIS. This component owns seven inventoried product files.
use crate::{
    InstalledIdentity, META, OWNED, OwnedManifest, UpdateDecision, compare_identities, digest,
    load, verify,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

const TRANSACTION: &str = ".iris-install-transaction";
const FILES: [&str; 7] = [
    "IrisLiveSTT.exe",
    "LICENSE",
    "THIRD_PARTY_NOTICES.md",
    "models/en-ru-uk.tzf",
    "models/silero_vad.onnx",
    META,
    OWNED,
];
const PAYLOAD: [&str; 5] = [
    "IrisLiveSTT.exe",
    "LICENSE",
    "THIRD_PARTY_NOTICES.md",
    "models/en-ru-uk.tzf",
    "models/silero_vad.onnx",
];
const LEGACY_PAYLOAD: [&str; 3] = ["IrisLiveSTT.exe", "LICENSE", "THIRD_PARTY_NOTICES.md"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyOutcome {
    Installed,
    Current,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryOutcome {
    None,
    PreviousRestored,
    CandidateCommitted,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    schema: u32,
    existing: bool,
    new_identity: InstalledIdentity,
    previous_identity: Option<InstalledIdentity>,
}

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn directory(path: &Path) -> Result<(), String> {
    let info = fs::symlink_metadata(path).map_err(error)?;
    if !info.file_type().is_dir() || info.file_type().is_symlink() {
        return Err(format!("Unsafe Setup directory: {}", path.display()));
    }
    Ok(())
}

fn regular(path: &Path) -> Result<(), String> {
    let info = fs::symlink_metadata(path).map_err(error)?;
    if !info.file_type().is_file() || info.file_type().is_symlink() {
        return Err(format!("Unexpected Setup file type: {}", path.display()));
    }
    Ok(())
}

fn no_symlink_ancestors(path: &Path) -> Result<(), String> {
    for parent in path.ancestors() {
        if parent.exists() {
            directory(parent)?;
        }
    }
    Ok(())
}

fn owned(root: &Path) -> Result<OwnedManifest, String> {
    let identity: InstalledIdentity = load(&root.join(META))?;
    let manifest: OwnedManifest = load(&root.join(OWNED))?;
    let expected: &[&str] = if identity.version == "2.2" {
        &LEGACY_PAYLOAD
    } else {
        &PAYLOAD
    };
    if identity != manifest.identity || manifest.files.len() != expected.len() {
        return Err("Installation metadata and payload inventory disagree".into());
    }
    for (entry, expected) in manifest.files.iter().zip(expected) {
        if entry.path != *expected {
            return Err("Installation inventory contains unexpected files".into());
        }
    }
    verify(root, &manifest)?;
    Ok(manifest)
}

/// Verify a managed image and all its ancestor path types before any
/// privileged removal or replacement. Never follows directory symlinks.
///
/// # Errors
/// A foreign or incomplete installation, unsafe path or mismatched digest.
pub fn verify_managed(root: &Path) -> Result<InstalledIdentity, String> {
    no_symlink_ancestors(root)?;
    directory(root)?;
    let checked = owned(root)?;
    Ok(checked.identity)
}

fn current(root: &Path) -> Result<Option<OwnedManifest>, String> {
    if !root.exists() {
        return Ok(None);
    }
    directory(root)?;
    if root.join(META).exists() || root.join(OWNED).exists() {
        return owned(root).map(Some);
    }
    if fs::read_dir(root).map_err(error)?.next().is_some() {
        return Err("Unregistered nonempty installation directory; refusing overwrite".into());
    }
    Ok(None)
}

fn transaction(root: &Path) -> PathBuf {
    root.join(TRANSACTION)
}

fn files_dir(root: &Path, subdir: &str) -> PathBuf {
    transaction(root).join(subdir)
}

fn prepare(
    source: &Path,
    root: &Path,
    incoming: &OwnedManifest,
    previous: Option<&OwnedManifest>,
) -> Result<(), String> {
    let journal_dir = transaction(root);
    fs::create_dir(&journal_dir).map_err(error)?;
    let new_dir = files_dir(root, "new");
    fs::create_dir(&new_dir).map_err(error)?;
    for item in FILES {
        regular(&source.join(item))?;
        if let Some(parent) = new_dir.join(item).parent() {
            fs::create_dir_all(parent).map_err(error)?;
        }
        fs::copy(source.join(item), new_dir.join(item)).map_err(error)?;
        if digest(&source.join(item))? != digest(&new_dir.join(item))? {
            return Err(format!("Setup staging bytes changed: {item}"));
        }
    }
    if let Some(previous) = previous {
        let old_dir = files_dir(root, "old");
        fs::create_dir(&old_dir).map_err(error)?;
        for item in FILES {
            if previous.identity.version == "2.2" && item.starts_with("models/") {
                continue;
            }
            regular(&root.join(item))?;
            if let Some(parent) = old_dir.join(item).parent() {
                fs::create_dir_all(parent).map_err(error)?;
            }
            fs::copy(root.join(item), old_dir.join(item)).map_err(error)?;
            if digest(&root.join(item))? != digest(&old_dir.join(item))? {
                return Err(format!("Previous installation backup changed: {item}"));
            }
        }
    }
    let marker = Journal {
        schema: 1,
        existing: previous.is_some(),
        new_identity: incoming.identity.clone(),
        previous_identity: previous.map(|owned| owned.identity.clone()),
    };
    crate::save(&journal_dir.join("journal.json"), &marker)
}

fn replace_files(
    root: &Path,
    mut step: impl FnMut(usize) -> Result<(), String>,
) -> Result<(), String> {
    let prepared = files_dir(root, "new");
    for (i, name) in FILES.iter().enumerate() {
        let target = root.join(name);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(error)?;
        }
        if target.exists() {
            regular(&target)?;
            fs::remove_file(&target).map_err(error)?;
        }
        fs::rename(prepared.join(name), &target).map_err(error)?;
        step(i + 1)?;
    }
    Ok(())
}

fn rollback(root: &Path, journal: &Journal) -> Result<(), String> {
    if journal.schema != 1
        || journal.existing != journal.previous_identity.is_some()
        || journal.new_identity.validate().is_err()
    {
        return Err("Invalid recovery journal; no files were deleted".into());
    }
    if journal.existing {
        let old = files_dir(root, "old");
        directory(&old)?;
        let manifest = owned(&old)?;
        if journal.previous_identity.as_ref() != Some(&manifest.identity) {
            return Err("Recovery backup identity differs from journal".into());
        }
    }
    for item in FILES {
        let target = root.join(item);
        if target.exists() {
            regular(&target)?;
            fs::remove_file(&target).map_err(error)?;
        }
        let omitted_legacy_model = journal
            .previous_identity
            .as_ref()
            .is_some_and(|prior| prior.version == "2.2" && item.starts_with("models/"));
        if journal.existing && !omitted_legacy_model {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(error)?;
            }
            fs::copy(files_dir(root, "old").join(item), &target).map_err(error)?;
        }
    }
    if journal.existing {
        owned(root)?;
        if journal
            .previous_identity
            .as_ref()
            .is_some_and(|prior| prior.version == "2.2")
            && root.join("models").exists()
        {
            // The previous version shipped no installer-owned models.
            // Remove only the empty directory created by this transaction.
            fs::remove_dir(root.join("models")).map_err(error)?;
        }
    } else {
        // A failed fresh install must remain retryable without removing
        // unrelated files from a machine's existing directory hierarchy.
        let _ = fs::remove_dir(root.join("models"));
    }
    Ok(())
}

/// Recover a power-loss interruption before any new installation operation.
///
/// # Errors
/// Invalid transaction ownership, damaged backup or inability to restore files.
pub fn recover(root: &Path) -> Result<RecoveryOutcome, String> {
    let pending = transaction(root);
    if !pending.exists() {
        return Ok(RecoveryOutcome::None);
    }
    directory(root)?;
    directory(&pending)?;
    let journal: Journal = load(&pending.join("journal.json"))?;
    if journal.schema != 1 || journal.new_identity.validate().is_err() {
        return Err("Invalid or uncommitted Setup recovery journal".into());
    }
    let finished = pending.join("committed").exists();
    let outcome = if finished {
        let installed = owned(root)?;
        if installed.identity != journal.new_identity {
            return Err("Committed installation differs from its recovery marker".into());
        }
        RecoveryOutcome::CandidateCommitted
    } else {
        rollback(root, &journal)?;
        RecoveryOutcome::PreviousRestored
    };
    fs::remove_dir_all(&pending).map_err(error)?;
    Ok(outcome)
}

fn begin_with_hook(
    source: &Path,
    root: &Path,
    require_existing: bool,
    step: impl FnMut(usize) -> Result<(), String>,
) -> Result<ApplyOutcome, String> {
    directory(source)?;
    let incoming = owned(source)?;
    no_symlink_ancestors(root)?;
    if !root.exists() {
        if require_existing {
            return Err("Update requires an existing managed installation".into());
        }
        fs::create_dir(root).map_err(error)?;
    }
    recover(root)?;
    let previous = current(root)?;
    if require_existing && previous.is_none() {
        return Err("Update requires an existing managed installation".into());
    }
    if let Some(old) = &previous {
        if old.identity.version == "2.2" && root.join("models").exists() {
            return Err("Legacy installation has unmanaged model files; refusing overwrite".into());
        }
        match compare_identities(&incoming.identity, &old.identity)? {
            UpdateDecision::Current => return Ok(ApplyOutcome::Current),
            UpdateDecision::Newer => {}
        }
    }
    let prepared = prepare(source, root, &incoming, previous.as_ref());
    if let Err(failure) = prepared {
        // Until journal.json exists, source files have not been replaced.
        if !transaction(root).join("journal.json").exists() {
            let _ = fs::remove_dir_all(transaction(root));
        }
        return Err(format!(
            "Failed to prepare installation; no files replaced: {failure}"
        ));
    }
    let result = replace_files(root, step).and_then(|()| {
        let installed = owned(root)?;
        if installed != incoming {
            return Err("Installed file inventory differs from signed candidate".into());
        }
        Ok(())
    });
    if let Err(failure) = result {
        return match recover(root) {
            Ok(_) => Err(format!(
                "Setup failed and previous installation was restored: {failure}"
            )),
            Err(recovery) => Err(format!(
                "Setup failed: {failure}. Recovery requires administrator action: {recovery}"
            )),
        };
    }
    Ok(ApplyOutcome::Installed)
}

/// Finalize a prepared installation only after NSIS created its uninstaller
/// and completed product registration.
///
/// # Errors
/// Invalid or missing transaction journal, incomplete candidate or I/O error.
pub fn commit(root: &Path) -> Result<(), String> {
    let dir = transaction(root);
    directory(&dir)?;
    let journal: Journal = load(&dir.join("journal.json"))?;
    if journal.schema != 1 || journal.new_identity.validate().is_err() {
        return Err("Invalid commit journal".into());
    }
    let final_image = owned(root)?;
    if final_image.identity != journal.new_identity {
        return Err("Cannot commit an incomplete product image".into());
    }
    let marker = dir.join("committed");
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(marker)
        .map_err(error)?;
    file.sync_all().map_err(error)?;
    drop(file);
    // The durable marker commits the verified product image. A failed
    // best-effort cleanup cannot turn a successful install into a rollback.
    // The next invocation removes a committed journal after re-verification.
    let _ = fs::remove_dir_all(&dir);
    Ok(())
}

/// Prepare a verified installation while retaining a recovery journal.
///
/// # Errors
/// Invalid target, cross-channel downgrade or failed restoration.
pub fn begin(source: &Path, root: &Path, require_existing: bool) -> Result<ApplyOutcome, String> {
    begin_with_hook(source, root, require_existing, |_| Ok(()))
}

/// Transactional installation of a checked source bundle. No registry writes,
/// process killing, UAC, user model deletion or network activity.
///
/// # Errors
/// Invalid payload, downgrade, active executable lock, or failed rollback.
pub fn apply(
    source: &Path,
    destination: &Path,
    require_existing: bool,
) -> Result<ApplyOutcome, String> {
    let outcome = begin(source, destination, require_existing)?;
    if outcome == ApplyOutcome::Installed {
        commit(destination)?;
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PRODUCT, TARGET, save, stage};
    use std::{
        env,
        time::{SystemTime, UNIX_EPOCH},
    };

    struct Fixture {
        root: PathBuf,
    }

    impl Fixture {
        fn new() -> Result<Self, String> {
            let time = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_err(error)?
                .as_nanos();
            let root =
                env::temp_dir().join(format!("iris-maintenance-{}-{time}", std::process::id()));
            fs::create_dir(&root).map_err(error)?;
            Ok(Self { root })
        }

        fn payload(
            &self,
            name: &str,
            version: &str,
            revision: u32,
            sequence: u32,
        ) -> Result<PathBuf, String> {
            let path = self.root.join(name);
            fs::create_dir(&path).map_err(error)?;
            for item in PAYLOAD {
                let target = path.join(item);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(error)?;
                }
                fs::write(target, format!("{name}:{item}")).map_err(error)?;
            }
            let identity = InstalledIdentity {
                schema: 1,
                product: PRODUCT.into(),
                target: TARGET.into(),
                channel: "nightly".into(),
                version: version.into(),
                sequence,
                revision,
                commit: format!("{sequence:040x}"),
            };
            let manifest = stage(&path, identity)?;
            save(&path.join(META), &manifest.identity)?;
            save(&path.join(OWNED), &manifest)?;
            Ok(path)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn legacy_22_can_upgrade_and_roll_back_without_losing_owned_files() -> Result<(), String> {
        let fixture = Fixture::new()?;
        let root = fixture.root.join("installation");
        fs::create_dir(&root).map_err(error)?;
        let identity = InstalledIdentity {
            schema: 1,
            product: PRODUCT.into(),
            target: TARGET.into(),
            channel: "nightly".into(),
            version: "2.2".into(),
            sequence: 30,
            revision: 3,
            commit: "a".repeat(40),
        };
        let mut files = Vec::new();
        for name in LEGACY_PAYLOAD {
            fs::write(root.join(name), format!("old:{name}")).map_err(error)?;
            files.push(crate::OwnedFile {
                path: name.into(),
                sha256: digest(&root.join(name))?,
            });
        }
        let old = OwnedManifest { identity, files };
        save(&root.join(META), &old.identity)?;
        save(&root.join(OWNED), &old)?;
        let incoming = fixture.payload("new", "1.1.1", 1, 31)?;
        assert_eq!(begin(&incoming, &root, true)?, ApplyOutcome::Installed);
        assert_eq!(owned(&root)?.identity.version, "1.1.1");
        assert_eq!(recover(&root)?, RecoveryOutcome::PreviousRestored);
        assert_eq!(owned(&root)?, old);
        assert!(!root.join("models/en-ru-uk.tzf").exists());
        assert_eq!(begin(&incoming, &root, true)?, ApplyOutcome::Installed);
        commit(&root)?;
        assert_eq!(owned(&root)?.identity.version, "1.1.1");
        Ok(())
    }

    #[test]
    fn managed_upgrade_preserves_unrelated_files() -> Result<(), String> {
        let fixture = Fixture::new()?;
        let root = fixture.root.join("installation");
        let first = fixture.payload("first", "1.1.1", 1, 10)?;
        let second = fixture.payload("second", "1.1.1", 2, 11)?;
        assert_eq!(apply(&first, &root, false)?, ApplyOutcome::Installed);
        fs::write(root.join("my-settings"), b"keep me").map_err(error)?;
        assert_eq!(apply(&second, &root, true)?, ApplyOutcome::Installed);
        assert_eq!(owned(&root)?.identity.revision, 2);
        assert_eq!(
            fs::read(root.join("my-settings")).map_err(error)?,
            b"keep me"
        );
        assert!(!transaction(&root).exists());
        Ok(())
    }

    #[test]
    fn failed_upgrade_restores_previous_version() -> Result<(), String> {
        let fixture = Fixture::new()?;
        let root = fixture.root.join("installation");
        let first = fixture.payload("first", "1.1.1", 1, 10)?;
        let second = fixture.payload("second", "1.1.1", 2, 11)?;
        apply(&first, &root, false)?;
        let original = fs::read(root.join("IrisLiveSTT.exe")).map_err(error)?;
        let failure = begin_with_hook(&second, &root, true, |step| {
            if step == 2 {
                Err("injected post-copy fault".into())
            } else {
                Ok(())
            }
        });
        assert!(failure.is_err());
        assert_eq!(owned(&root)?.identity.revision, 1);
        assert_eq!(
            fs::read(root.join("IrisLiveSTT.exe")).map_err(error)?,
            original
        );
        assert!(!transaction(&root).exists());
        Ok(())
    }

    #[test]
    fn interrupted_upgrade_can_be_recovered() -> Result<(), String> {
        let fixture = Fixture::new()?;
        let root = fixture.root.join("installation");
        let first = fixture.payload("first", "1.1.1", 1, 10)?;
        let second = fixture.payload("second", "1.1.1", 2, 11)?;
        apply(&first, &root, false)?;
        let prior = owned(&root)?;
        let incoming = owned(&second)?;
        prepare(&second, &root, &incoming, Some(&prior))?;
        let result = replace_files(&root, |index| {
            if index == 1 {
                Err("simulated power loss".into())
            } else {
                Ok(())
            }
        });
        assert!(result.is_err());
        assert_eq!(recover(&root)?, RecoveryOutcome::PreviousRestored);
        assert_eq!(owned(&root)?, prior);
        assert_eq!(recover(&root)?, RecoveryOutcome::None);
        Ok(())
    }

    #[test]
    fn unfinished_setup_is_rolled_back_until_explicit_commit() -> Result<(), String> {
        let fixture = Fixture::new()?;
        let root = fixture.root.join("installation");
        let first = fixture.payload("first", "1.1.1", 1, 10)?;
        let second = fixture.payload("second", "1.1.1", 2, 11)?;
        apply(&first, &root, false)?;
        assert_eq!(begin(&second, &root, true)?, ApplyOutcome::Installed);
        assert_eq!(owned(&root)?.identity.revision, 2);
        assert_eq!(recover(&root)?, RecoveryOutcome::PreviousRestored);
        assert_eq!(owned(&root)?.identity.revision, 1);
        assert_eq!(begin(&second, &root, true)?, ApplyOutcome::Installed);
        commit(&root)?;
        assert_eq!(owned(&root)?.identity.revision, 2);
        assert_eq!(recover(&root)?, RecoveryOutcome::None);
        Ok(())
    }

    #[test]
    fn a_valid_committed_transaction_is_not_rolled_back() -> Result<(), String> {
        let fixture = Fixture::new()?;
        let root = fixture.root.join("installation");
        let first = fixture.payload("first", "1.1.1", 1, 10)?;
        let second = fixture.payload("second", "1.1.1", 2, 11)?;
        apply(&first, &root, false)?;
        begin(&second, &root, true)?;
        fs::write(transaction(&root).join("committed"), b"").map_err(error)?;
        assert_eq!(recover(&root)?, RecoveryOutcome::CandidateCommitted);
        assert_eq!(owned(&root)?.identity.revision, 2);
        Ok(())
    }

    #[test]
    fn no_install_into_foreign_directory_or_cross_channel() -> Result<(), String> {
        let fixture = Fixture::new()?;
        let root = fixture.root.join("installation");
        fs::create_dir(&root).map_err(error)?;
        fs::write(root.join("unknown.exe"), b"foreign").map_err(error)?;
        let pack = fixture.payload("pack", "1.1.1", 1, 10)?;
        assert!(apply(&pack, &root, false).is_err());
        assert!(apply(&pack, &fixture.root.join("not-installed"), true).is_err());
        assert!(root.join("unknown.exe").exists());
        Ok(())
    }
}
