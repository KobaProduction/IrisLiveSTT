//! Validate publicly released Windows Setup candidates against one canonical
//! GitHub release and the same schema-3 manifest used by Android.
//!
//! Network transport is deliberately separate; this module handles only
//! bounded, caller-supplied response bytes and SHA-256/identity checks.

use crate::{InstalledIdentity, UpdateDecision, compare_identities, digest};
use iris_live_stt_domain::release::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};

const RELEASE_DOWNLOADS: &str = "https://github.com/KobaProduction/IrisLiveSTT/releases/download/";
pub const NIGHTLY_API: &str =
    "https://api.github.com/repos/KobaProduction/IrisLiveSTT/releases/tags/nightly";
pub const STABLE_API: &str =
    "https://api.github.com/repos/KobaProduction/IrisLiveSTT/releases/latest";
pub const MAX_RELEASE_JSON: usize = 512 * 1024;
pub const MAX_MANIFEST_JSON: usize = 16 * 1024;
const MAX_APK: u64 = 256 * 1024 * 1024;
const MAX_SETUP: u64 = 256 * 1024 * 1024;

#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    prerelease: bool,
    draft: bool,
    assets: Vec<GitHubAsset>,
}

#[derive(Deserialize)]
struct GitHubAsset {
    name: String,
    size: u64,
    digest: Option<String>,
    state: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReleaseManifest {
    schema: u32,
    version: String,
    channel: String,
    sequence: u32,
    commit: String,
    packages: BTreeMap<String, Package>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Package {
    name: String,
    size: u64,
    sha256: String,
    #[serde(default)]
    version_code: Option<u32>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowsCandidate {
    pub name: String,
    pub download_url: String,
    pub size: u64,
    pub sha256: String,
    pub channel: String,
    pub version: String,
    pub revision: u32,
    pub sequence: u32,
    pub commit: String,
}

impl WindowsCandidate {
    /// Verify the download is an unchanged copy of the exact selected asset.
    ///
    /// # Errors
    /// Path points to an invalid file or bytes differ from GitHub's published digest.
    pub fn verify_download(&self, path: &Path) -> Result<(), String> {
        let metadata = std::fs::symlink_metadata(path).map_err(|e| e.to_string())?;
        if metadata.len() != self.size || digest(path)? != self.sha256 {
            return Err("Downloaded Windows Setup does not match the release manifest".into());
        }
        Ok(())
    }
}

/// The only public endpoint used for the installed channel.
///
/// # Errors
/// A development/unrecognized installation must not contact the release feed.
pub fn endpoint(channel: &str) -> Result<&'static str, String> {
    match channel {
        "nightly" => Ok(NIGHTLY_API),
        "stable" => Ok(STABLE_API),
        _ => Err("Unsupported installed update channel".into()),
    }
}

/// Select only an uploaded manifest from a release matching the installed
/// product channel. The full manifest is separately verified by `evaluate`.
///
/// # Errors
/// Malformed release, unexpected channel, duplicate or untrusted asset URL.
pub fn manifest_url(release_bytes: &[u8], installed: &InstalledIdentity) -> Result<String, String> {
    installed.validate()?;
    if release_bytes.len() > MAX_RELEASE_JSON {
        return Err("GitHub release metadata is too large".into());
    }
    let release: GitHubRelease =
        serde_json::from_slice(release_bytes).map_err(|_| "Invalid GitHub release JSON")?;
    let expected = match installed.channel.as_str() {
        "nightly" => release.tag_name == "nightly" && release.prerelease,
        "stable" => release.tag_name.starts_with('v') && !release.prerelease,
        _ => false,
    };
    if release.draft || !expected {
        return Err("GitHub release does not match the installed update channel".into());
    }
    let asset = select_asset(&release, "release-manifest.json", MAX_MANIFEST_JSON as u64)?;
    Ok(asset.browser_download_url.clone())
}

fn hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn select_asset<'a>(
    release: &'a GitHubRelease,
    name: &str,
    max: u64,
) -> Result<&'a GitHubAsset, String> {
    let mut matching = release.assets.iter().filter(|asset| asset.name == name);
    let asset = matching
        .next()
        .ok_or("Release is missing the required asset")?;
    if matching.next().is_some() {
        return Err("Release contains duplicate named assets".into());
    }
    let url = format!("{RELEASE_DOWNLOADS}{}/{name}", release.tag_name);
    let digest = asset
        .digest
        .as_deref()
        .and_then(|sha| sha.strip_prefix("sha256:"));
    if asset.state != "uploaded"
        || asset.size == 0
        || asset.size > max
        || asset.browser_download_url != url
        || !digest.is_some_and(valid_digest)
    {
        return Err("Release asset URL, state, size or digest is not trusted".into());
    }
    Ok(asset)
}

fn check_package(
    release: &GitHubRelease,
    package: &Package,
    name: &str,
    version_code: Option<u32>,
    maximum: u64,
) -> Result<(), String> {
    if package.name != name
        || package.version_code != version_code
        || package.size == 0
        || package.size > maximum
        || !valid_digest(&package.sha256)
    {
        return Err("Published package identity differs from release manifest".into());
    }
    let asset = select_asset(release, name, maximum)?;
    if asset.size != package.size
        || asset.digest.as_deref() != Some(&format!("sha256:{}", package.sha256))
    {
        return Err("GitHub release asset differs from the signed manifest".into());
    }
    Ok(())
}

fn expected_name(channel: &str, version: &str, revision: u32, suffix: &str) -> String {
    let base = if channel == "nightly" {
        format!("IrisLiveSTT-nightly-{version}.{revision}")
    } else {
        format!("IrisLiveSTT-{version}")
    };
    format!("{base}-{suffix}")
}

fn nightly_revision(name: &str, version: &str, sequence: u32) -> Result<u32, String> {
    let prefix = format!("IrisLiveSTT-nightly-{version}.");
    let suffix = "-windows-x64-setup.exe";
    let rev = name
        .strip_prefix(&prefix)
        .and_then(|name| name.strip_suffix(suffix))
        .ok_or("Windows Setup does not encode the Nightly revision")?;
    let number: u32 = rev.parse().map_err(|_| "Invalid Nightly revision")?;
    if number == 0 || number > sequence || rev != number.to_string() {
        return Err("Nightly revision must be canonical and increasing".into());
    }
    Ok(number)
}

fn validate_manifest(
    release: &GitHubRelease,
    manifest: &ReleaseManifest,
) -> Result<(InstalledIdentity, u32), String> {
    if manifest.schema != 3
        || manifest.packages.len() != 3
        || !manifest.packages.contains_key("android")
        || !manifest.packages.contains_key("android-core")
        || !manifest.packages.contains_key("windows-x86_64")
    {
        return Err("Release manifest must describe Windows and two Android APKs".into());
    }
    let version: Version = manifest
        .version
        .parse()
        .map_err(|_| "Invalid X.Y.Z version")?;
    let valid_channel = match manifest.channel.as_str() {
        "nightly" => release.tag_name == "nightly" && release.prerelease,
        "stable" => release.tag_name == format!("v{version}") && !release.prerelease,
        _ => false,
    };
    if release.draft || !valid_channel {
        return Err("Draft or mismatched release channel".into());
    }
    let windows = manifest
        .packages
        .get("windows-x86_64")
        .ok_or("Windows Setup missing from manifest")?;
    let revision = if manifest.channel == "nightly" {
        nightly_revision(&windows.name, &manifest.version, manifest.sequence)?
    } else {
        0
    };
    let identity = InstalledIdentity {
        schema: 1,
        product: crate::PRODUCT.into(),
        target: crate::TARGET.into(),
        channel: manifest.channel.clone(),
        version: manifest.version.clone(),
        sequence: manifest.sequence,
        revision,
        commit: manifest.commit.clone(),
    };
    identity.validate()?;
    Ok((identity, revision))
}

fn validate_all_packages(
    release: &GitHubRelease,
    manifest: &ReleaseManifest,
    revision: u32,
) -> Result<(), String> {
    let code = u32::try_from(
        1000u64 + 2 * u64::from(manifest.sequence) + u64::from(manifest.channel == "stable"),
    )
    .map_err(|_| "Android version code exceeds its range")?;
    if code > 2_100_000_000 {
        return Err("Android versionCode exceeds its release limit".into());
    }
    for (key, suffix) in [
        ("android", "android.apk"),
        ("android-core", "android-core.apk"),
        ("windows-x86_64", "windows-x64-setup.exe"),
    ] {
        let package = manifest
            .packages
            .get(key)
            .ok_or("Missing required release package")?;
        let expected = expected_name(&manifest.channel, &manifest.version, revision, suffix);
        let (version_code, limit) = if key == "windows-x86_64" {
            (None, MAX_SETUP)
        } else {
            (Some(code), MAX_APK)
        };
        check_package(release, package, &expected, version_code, limit)?;
    }
    Ok(())
}

/// Evaluate the single GitHub Release against verified bytes of its schema-3
/// manifest and the already installed Windows product identity.
///
/// # Errors
/// JSON, missing assets, SHA-256, branch identity, rollback or channel mismatch.
pub fn evaluate(
    release_bytes: &[u8],
    manifest_bytes: &[u8],
    installed: &InstalledIdentity,
) -> Result<Option<WindowsCandidate>, String> {
    installed.validate()?;
    if release_bytes.len() > MAX_RELEASE_JSON || manifest_bytes.len() > MAX_MANIFEST_JSON {
        return Err("GitHub update metadata is too large".into());
    }
    let release: GitHubRelease =
        serde_json::from_slice(release_bytes).map_err(|_| "Invalid GitHub release JSON")?;
    let marker = select_asset(&release, "release-manifest.json", MAX_MANIFEST_JSON as u64)?;
    if marker.size != manifest_bytes.len() as u64
        || marker.digest.as_deref() != Some(&format!("sha256:{}", hex(manifest_bytes)))
    {
        return Err("Release manifest bytes differ from GitHub SHA-256".into());
    }
    let manifest: ReleaseManifest =
        serde_json::from_slice(manifest_bytes).map_err(|_| "Invalid schema-3 release manifest")?;
    let (identity, revision) = validate_manifest(&release, &manifest)?;
    validate_all_packages(&release, &manifest, revision)?;
    if compare_identities(&identity, installed)? == UpdateDecision::Current {
        return Ok(None);
    }
    let windows = manifest
        .packages
        .get("windows-x86_64")
        .ok_or("Missing Windows package")?;
    Ok(Some(WindowsCandidate {
        name: windows.name.clone(),
        download_url: format!("{RELEASE_DOWNLOADS}{}/{}", release.tag_name, windows.name),
        size: windows.size,
        sha256: windows.sha256.clone(),
        channel: manifest.channel,
        version: manifest.version,
        revision,
        sequence: manifest.sequence,
        commit: manifest.commit,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PRODUCT, TARGET};
    use serde_json::{Value, json};

    fn installed() -> InstalledIdentity {
        InstalledIdentity {
            schema: 1,
            product: PRODUCT.into(),
            target: TARGET.into(),
            channel: "nightly".into(),
            version: "1.1.1".into(),
            sequence: 44,
            revision: 2,
            commit: "a".repeat(40),
        }
    }

    fn fixture() -> Result<(Value, Vec<u8>), String> {
        let mut packages = serde_json::Map::new();
        for (key, suffix, code) in [
            ("android", "android.apk", Some(1090)),
            ("android-core", "android-core.apk", Some(1090)),
            ("windows-x86_64", "windows-x64-setup.exe", None),
        ] {
            let name = format!("IrisLiveSTT-nightly-1.1.1.3-{suffix}");
            let mut item = json!({"name":name,"size":128,"sha256":"b".repeat(64)});
            if let Some(value) = code {
                item["version_code"] = json!(value);
            }
            packages.insert(key.into(), item);
        }
        let manifest = json!({
            "schema":3,"version":"1.1.1","channel":"nightly",
            "sequence":45,"commit":"b".repeat(40),"packages":packages,
        });
        let bytes = serde_json::to_vec(&manifest).map_err(error)?;
        let mut assets = Vec::new();
        for package in manifest["packages"]
            .as_object()
            .ok_or("Not an object")?
            .values()
        {
            let name = package["name"].as_str().ok_or("Invalid name")?;
            assets.push(json!({
                "name":name,"size":128,"digest":format!("sha256:{}", "b".repeat(64)),
                "state":"uploaded","browser_download_url":
                    format!("{RELEASE_DOWNLOADS}nightly/{name}"),
            }));
        }
        assets.push(json!({
            "name":"release-manifest.json","size":bytes.len(),
            "digest":format!("sha256:{}", hex(&bytes)),
            "state":"uploaded","browser_download_url":
                format!("{RELEASE_DOWNLOADS}nightly/release-manifest.json"),
        }));
        Ok((
            json!({"tag_name":"nightly","prerelease":true,"draft":false,"assets":assets}),
            bytes,
        ))
    }

    fn check(
        release: &Value,
        bytes: &[u8],
        installed: &InstalledIdentity,
    ) -> Result<Option<WindowsCandidate>, String> {
        let source = serde_json::to_vec(release).map_err(error)?;
        evaluate(&source, bytes, installed)
    }

    fn error(error: impl std::fmt::Display) -> String {
        error.to_string()
    }

    #[test]
    fn full_release_checks_all_three_signed_packages() -> Result<(), String> {
        let (release, bytes) = fixture()?;
        let next = check(&release, &bytes, &installed())?.ok_or("Expected update")?;
        assert_eq!(next.revision, 3);
        assert_eq!(next.sequence, 45);
        assert_eq!(
            next.name,
            "IrisLiveSTT-nightly-1.1.1.3-windows-x64-setup.exe"
        );
        let mut current = installed();
        current.sequence = 45;
        current.revision = 3;
        current.commit = "b".repeat(40);
        assert!(check(&release, &bytes, &current)?.is_none());
        Ok(())
    }

    #[test]
    fn changed_manifest_or_missing_windows_asset_fails_closed() -> Result<(), String> {
        let (mut release, mut bytes) = fixture()?;
        bytes.push(b' ');
        assert!(check(&release, &bytes, &installed()).is_err());
        let (_, valid) = fixture()?;
        let list = release["assets"].as_array_mut().ok_or("Expected assets")?;
        list.retain(|a| a["name"] != "IrisLiveSTT-nightly-1.1.1.3-windows-x64-setup.exe");
        assert!(check(&release, &valid, &installed()).is_err());
        Ok(())
    }

    #[test]
    fn manifest_locator_requires_a_matching_published_channel() -> Result<(), String> {
        let (mut release, _) = fixture()?;
        let source = serde_json::to_vec(&release).map_err(error)?;
        assert_eq!(
            manifest_url(&source, &installed())?,
            format!("{RELEASE_DOWNLOADS}nightly/release-manifest.json")
        );
        release["draft"] = json!(true);
        let source = serde_json::to_vec(&release).map_err(error)?;
        assert!(manifest_url(&source, &installed()).is_err());
        Ok(())
    }

    #[test]
    fn release_url_channel_and_duplicate_assets_are_checked() -> Result<(), String> {
        let (mut release, bytes) = fixture()?;
        release["prerelease"] = json!(false);
        assert!(check(&release, &bytes, &installed()).is_err());
        release["prerelease"] = json!(true);
        release["assets"][0]["browser_download_url"] = json!("https://example.com/evil.exe");
        assert!(check(&release, &bytes, &installed()).is_err());
        let (mut release, bytes) = fixture()?;
        let duplicated = release["assets"][0].clone();
        release["assets"]
            .as_array_mut()
            .ok_or("Expected assets")?
            .push(duplicated);
        assert!(check(&release, &bytes, &installed()).is_err());
        Ok(())
    }

    #[test]
    fn cross_channel_and_downgrade_are_rejected() -> Result<(), String> {
        let (release, bytes) = fixture()?;
        let mut other = installed();
        other.channel = "stable".into();
        other.revision = 0;
        assert!(check(&release, &bytes, &other).is_err());
        let mut newer = installed();
        newer.sequence = 46;
        newer.revision = 4;
        assert!(check(&release, &bytes, &newer).is_err());
        Ok(())
    }
}
