//! Offline Windows installation metadata, matching the installed Blazer layout.
//! No registry access, network requests or installer execution in this crate.
#![forbid(unsafe_code)]

pub mod release_feed;
pub mod release_service;
pub mod transaction;

use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{Read, Write},
    path::{Component, Path},
};

use iris_live_stt_domain::release::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const PRODUCT: &str = "KobaProduction.ASR.Windows";
pub const TARGET: &str = "windows-x86_64";
pub const META: &str = "app-installation.json";
pub const OWNED: &str = "app-owned-files.json";
const MAX_HASH_BYTES: u64 = 512 * 1024 * 1024;
const MAX_DOCUMENT_BYTES: u64 = 32 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct InstalledIdentity {
    pub schema: u32,
    pub product: String,
    pub target: String,
    pub channel: String,
    pub version: String,
    pub sequence: u32,
    pub revision: u32,
    pub commit: String,
}

impl InstalledIdentity {
    /// Validates a Windows x64 release identity without contacting GitHub.
    /// # Errors
    /// Invalid release channel, version, commit, sequence or product.
    pub fn validate(&self) -> Result<(), String> {
        if self.schema != 1 || self.product != PRODUCT || self.target != TARGET {
            return Err("Unsupported Windows product or installation schema".into());
        }
        if !matches!(self.channel.as_str(), "stable" | "nightly") {
            return Err("Unsupported Windows update channel".into());
        }
        if (self.version.parse::<Version>().is_err() && self.version != "2.2") || self.sequence == 0
        {
            return Err("Invalid Windows release version or sequence".into());
        }
        if (self.channel == "stable" && self.revision != 0)
            || (self.channel == "nightly" && (self.revision == 0 || self.revision > self.sequence))
        {
            return Err("Invalid Windows channel revision".into());
        }
        if self.commit.len() != 40
            || !self
                .commit
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err("Invalid source commit identity".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct OwnedFile {
    pub path: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct OwnedManifest {
    #[serde(flatten)]
    pub identity: InstalledIdentity,
    pub files: Vec<OwnedFile>,
}

impl OwnedManifest {
    /// Checks installation identity, relative owned paths and digest format.
    /// # Errors
    /// Bad schema, duplicate paths, unsafe paths or SHA-256 values.
    pub fn validate(&self) -> Result<(), String> {
        self.identity.validate()?;
        if self.files.is_empty() || self.files.len() > 128 {
            return Err("Empty or excessive owned files list".into());
        }
        let mut unique = BTreeSet::new();
        for entry in &self.files {
            let path = Path::new(&entry.path);
            let safe = path
                .components()
                .all(|component| matches!(component, Component::Normal(_)));
            if !safe
                || path.as_os_str().is_empty()
                || entry.path.contains(':')
                || entry.path.contains('\\')
            {
                return Err("Unsafe installer-owned relative path".into());
            }
            let lower = entry.path.to_ascii_lowercase();
            if !unique.insert(lower) {
                return Err("Duplicate installed file path".into());
            }
            if entry.sha256.len() != 64
                || !entry
                    .sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            {
                return Err("Invalid installed file digest".into());
            }
        }
        Ok(())
    }
}

/// Hash a regular file, rejecting symlinks and unexpectedly large inputs.
/// # Errors
/// File missing/invalid, I/O failure or size exceeds the configured maximum.
pub fn digest(path: &Path) -> Result<String, String> {
    let info = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if !info.file_type().is_file() || info.len() == 0 || info.len() > MAX_HASH_BYTES {
        return Err("Installer file must be regular, nonempty and bounded".into());
    }
    let mut file = File::open(path).map_err(|error| error.to_string())?;
    let mut hasher = Sha256::new();
    let mut chunk = [0u8; 16384];
    let mut read_bytes = 0u64;
    loop {
        let n = file.read(&mut chunk).map_err(|error| error.to_string())?;
        if n == 0 {
            break;
        }
        read_bytes = read_bytes
            .checked_add(u64::try_from(n).map_err(|e| e.to_string())?)
            .ok_or("File size overflow")?;
        if read_bytes > MAX_HASH_BYTES {
            return Err("Installer file grew beyond size limit".into());
        }
        hasher.update(&chunk[..n]);
    }
    if read_bytes != info.len() {
        return Err("Installer file changed while hashing".into());
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Build immutable installation metadata from the actual local staging files.
/// # Errors
/// Invalid identity or incomplete staging payload.
pub fn stage(root: &Path, identity: InstalledIdentity) -> Result<OwnedManifest, String> {
    identity.validate()?;
    let mut files = Vec::new();
    for name in [
        "IrisLiveSTT.exe",
        "LICENSE",
        "THIRD_PARTY_NOTICES.md",
        "models/en-ru-uk.tzf",
        "models/silero_vad.onnx",
    ] {
        files.push(OwnedFile {
            path: name.to_owned(),
            sha256: digest(&root.join(name))?,
        });
    }
    let manifest = OwnedManifest { identity, files };
    manifest.validate()?;
    Ok(manifest)
}

/// Verify a local installation. Never deletes or modifies installed files.
/// # Errors
/// Missing or unexpectedly modified files/metadata.
pub fn verify(root: &Path, manifest: &OwnedManifest) -> Result<(), String> {
    manifest.validate()?;
    for item in &manifest.files {
        if digest(&root.join(&item.path))? != item.sha256 {
            return Err(format!("Installed file has changed: {}", item.path));
        }
    }
    Ok(())
}

/// Write an installation document without silently overwriting one.
/// # Errors
/// JSON, permissions, size or existing-file conflict.
pub fn save<T: Serialize>(target: &Path, doc: &T) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(doc).map_err(|error| error.to_string())?;
    if data.len() as u64 > MAX_DOCUMENT_BYTES {
        return Err("Installation metadata is too large".into());
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)
        .map_err(|error| error.to_string())?;
    file.write_all(&data).map_err(|error| error.to_string())
}

/// Parse a bounded JSON metadata document.
/// # Errors
/// Unsupported or malformed document, oversize or I/O error.
pub fn load<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    let info = fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if !info.is_file() || info.len() > MAX_DOCUMENT_BYTES {
        return Err("Invalid installation metadata file".into());
    }
    let content = fs::read(path).map_err(|error| error.to_string())?;
    serde_json::from_slice(&content).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{InstalledIdentity, OwnedFile, OwnedManifest, PRODUCT, TARGET};

    fn identity() -> InstalledIdentity {
        InstalledIdentity {
            schema: 1,
            product: PRODUCT.into(),
            target: TARGET.into(),
            channel: "nightly".into(),
            version: "1.1.1".into(),
            sequence: 31,
            revision: 1,
            commit: "a".repeat(40),
        }
    }

    #[test]
    fn identity_matches_blazer_style_installed_metadata() -> Result<(), String> {
        identity().validate()?;
        let mut bad = identity();
        bad.target = "linux-x86_64".into();
        assert!(bad.validate().is_err());
        bad.target = TARGET.into();
        bad.channel = "preview".into();
        assert!(bad.validate().is_err());
        Ok(())
    }

    #[test]
    fn owned_files_reject_traversal_or_duplicate_paths() {
        for bad in [
            "../shared/settings.redb",
            "C:/Windows/system.ini",
            "models\\foo",
            "/etc/passwd",
        ] {
            let manifest = OwnedManifest {
                identity: identity(),
                files: vec![OwnedFile {
                    path: bad.into(),
                    sha256: "a".repeat(64),
                }],
            };
            assert!(manifest.validate().is_err(), "Accepted {bad}");
        }
        let manifest = OwnedManifest {
            identity: identity(),
            files: vec![
                OwnedFile {
                    path: "IRISLIVESTT.EXE".into(),
                    sha256: "a".repeat(64),
                },
                OwnedFile {
                    path: "IrisLiveSTT.exe".into(),
                    sha256: "b".repeat(64),
                },
            ],
        };
        assert!(manifest.validate().is_err());
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowsUpdateFeed {
    pub schema: u32,
    pub product: String,
    pub target: String,
    pub channel: String,
    pub version: String,
    pub sequence: u32,
    pub revision: u32,
    pub commit: String,
    pub installer: DownloadedInstaller,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DownloadedInstaller {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UpdateDecision {
    Current,
    Newer,
}

impl WindowsUpdateFeed {
    /// Rejects inconsistent release identity, channel or untrusted package names.
    /// # Errors
    /// Invalid release fields, overly large installer or noncanonical digest.
    pub fn validate(&self) -> Result<(), String> {
        let identity = InstalledIdentity {
            schema: self.schema,
            product: self.product.clone(),
            target: self.target.clone(),
            channel: self.channel.clone(),
            version: self.version.clone(),
            sequence: self.sequence,
            revision: self.revision,
            commit: self.commit.clone(),
        };
        identity.validate()?;
        let expected = if self.channel == "stable" {
            format!("IrisLiveSTT-{}-windows-x64-setup.exe", self.version)
        } else {
            format!(
                "IrisLiveSTT-nightly-{}.{}-windows-x64-setup.exe",
                self.version, self.revision
            )
        };
        let valid_name = self.installer.name == expected;
        if !valid_name {
            return Err("Windows update installer filename does not match release identity".into());
        }
        if self.installer.size == 0 || self.installer.size > MAX_HASH_BYTES {
            return Err("Windows update installer size is invalid".into());
        }
        if self.installer.sha256.len() != 64
            || !self
                .installer
                .sha256
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return Err("Windows update installer digest is invalid".into());
        }
        Ok(())
    }

    /// Compare a downloaded feed with installed identity without changing files.
    /// # Errors
    /// Invalid release bytes metadata, cross-channel upgrade or downgrade.
    pub fn compare(&self, installed: &InstalledIdentity) -> Result<UpdateDecision, String> {
        self.validate()?;
        let offered = InstalledIdentity {
            schema: self.schema,
            product: self.product.clone(),
            target: self.target.clone(),
            channel: self.channel.clone(),
            version: self.version.clone(),
            sequence: self.sequence,
            revision: self.revision,
            commit: self.commit.clone(),
        };
        compare_identities(&offered, installed)
    }

    /// Verify the actual downloaded installer bytes before launch.
    /// # Errors
    /// Download does not match size and SHA-256 in the verified release feed.
    pub fn verify_download(&self, package_path: &Path) -> Result<(), String> {
        self.validate()?;
        let info = fs::symlink_metadata(package_path).map_err(|e| e.to_string())?;
        if info.len() != self.installer.size || digest(package_path)? != self.installer.sha256 {
            return Err("Downloaded Windows installer failed verification".into());
        }
        Ok(())
    }
}

/// Compare verified installation identities before replacing managed files.
///
/// # Errors
/// Invalid identity, cross-channel changes, downgrade or Stable immutability.
pub fn compare_identities(
    offered: &InstalledIdentity,
    installed: &InstalledIdentity,
) -> Result<UpdateDecision, String> {
    offered.validate()?;
    installed.validate()?;
    if offered.channel != installed.channel {
        return Err("Cross-channel update is forbidden".into());
    }
    // The operator reset the public version from legacy 2.2 to 1.1.1.
    // Preserve in-place Windows upgrades by checking a newer build sequence.
    if installed.version == "2.2" && offered.version == "1.1.1" {
        return if offered.sequence > installed.sequence {
            Ok(UpdateDecision::Newer)
        } else {
            Err("Reset-line Windows update requires a later build".into())
        };
    }
    let current: Version = installed.version.parse().map_err(|e: &str| e.to_owned())?;
    let next: Version = offered.version.parse().map_err(|e: &str| e.to_owned())?;
    if next < current || offered.sequence < installed.sequence {
        return Err("Windows update would downgrade the installed app".into());
    }
    if offered.channel == "nightly" && next == current && offered.revision < installed.revision {
        return Err("Windows Nightly revision would go backwards".into());
    }
    if next == current && offered.sequence == installed.sequence {
        if offered.commit != installed.commit || offered.revision != installed.revision {
            return Err("Different commit or revision at the same release identity".into());
        }
        return Ok(UpdateDecision::Current);
    }
    if offered.channel == "stable" && next == current {
        return Err("Stable release cannot be replaced within the same base version".into());
    }
    Ok(UpdateDecision::Newer)
}

#[cfg(test)]
mod update_tests {
    use super::{
        DownloadedInstaller, InstalledIdentity, PRODUCT, TARGET, UpdateDecision, WindowsUpdateFeed,
    };

    fn fixture(channel: &str, version: &str, sequence: u32, commit: &str) -> WindowsUpdateFeed {
        WindowsUpdateFeed {
            schema: 1,
            product: PRODUCT.into(),
            target: TARGET.into(),
            channel: channel.into(),
            version: version.into(),
            sequence,
            revision: u32::from(channel == "nightly"),
            commit: commit.into(),
            installer: DownloadedInstaller {
                name: if channel == "nightly" {
                    format!("IrisLiveSTT-nightly-{version}.1-windows-x64-setup.exe")
                } else {
                    format!("IrisLiveSTT-{version}-windows-x64-setup.exe")
                },
                size: 10,
                sha256: "a".repeat(64),
            },
        }
    }

    #[test]
    fn reset_from_legacy_22_accepts_only_newer_111() -> Result<(), String> {
        let installed = InstalledIdentity {
            schema: 1,
            product: PRODUCT.into(),
            target: TARGET.into(),
            channel: "nightly".into(),
            version: "2.2".into(),
            sequence: 30,
            revision: 3,
            commit: "a".repeat(40),
        };
        let next = fixture("nightly", "1.1.1", 31, &"b".repeat(40));
        assert_eq!(next.compare(&installed)?, UpdateDecision::Newer);
        let old_sequence = fixture("nightly", "1.1.1", 30, &"b".repeat(40));
        assert!(old_sequence.compare(&installed).is_err());
        Ok(())
    }

    #[test]
    fn comparison_never_downgrades_or_mixes_channels() -> Result<(), String> {
        let installed = InstalledIdentity {
            schema: 1,
            product: PRODUCT.into(),
            target: TARGET.into(),
            channel: "nightly".into(),
            version: "1.1.1".into(),
            sequence: 31,
            revision: 1,
            commit: "a".repeat(40),
        };
        let current = fixture("nightly", "1.1.1", 31, &installed.commit);
        assert_eq!(current.compare(&installed)?, UpdateDecision::Current);
        let newer = fixture("nightly", "1.1.1", 32, &"b".repeat(40));
        assert_eq!(newer.compare(&installed)?, UpdateDecision::Newer);
        let mut advanced = installed.clone();
        advanced.revision = 2;
        assert!(newer.compare(&advanced).is_err());
        let mut conflicting = fixture("nightly", "1.1.1", 31, &installed.commit);
        conflicting.revision = 2;
        conflicting.installer.name = "IrisLiveSTT-nightly-1.1.1.2-windows-x64-setup.exe".into();
        assert!(conflicting.compare(&installed).is_err());
        assert!(
            fixture("nightly", "1.1.1", 30, &installed.commit)
                .compare(&installed)
                .is_err()
        );
        assert!(
            fixture("stable", "1.1.2", 34, &installed.commit)
                .compare(&installed)
                .is_err()
        );
        assert!(
            fixture("nightly", "1.1.0", 33, &installed.commit)
                .compare(&installed)
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn invalid_update_feed_fails_closed() {
        let mut feed = fixture("stable", "1.1.2", 44, &"b".repeat(40));
        feed.installer.name = "..\\Windows\\explorer.exe".into();
        assert!(feed.validate().is_err());
        feed.installer.name = "IrisLiveSTT-stable-1.1.2-windows-x64-setup.exe".into();
        feed.installer.sha256 = "a".repeat(63);
        assert!(feed.validate().is_err());
    }
}
