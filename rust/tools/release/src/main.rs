//! Offline release identity / manifest generator; never calls GitHub or signs.
//! Semantic `vX.Y.Z`, rolling `Nightly X.Y.Z.N` and schema 3 manifest.
use std::{
    collections::BTreeMap,
    env,
    fs::{self, File},
    io::{self, Read, Write},
    path::Path,
    str::FromStr,
};

use iris_live_stt_domain::release::{Build, Channel, DEFAULT_ANDROID_VERSION_CODE_BASE, Version};
use serde::Serialize;
use sha2::{Digest, Sha256};

const MAX_APK: u64 = 256 * 1024 * 1024;
const MAX_MANIFEST: usize = 16 * 1024;

type Error = Box<dyn std::error::Error>;

#[derive(Clone, Debug, Serialize)]
struct Package {
    name: String,
    size: u64,
    sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    version_code: Option<u32>,
}

#[derive(Serialize)]
struct Manifest {
    schema: u32,
    version: String,
    channel: &'static str,
    sequence: u32,
    commit: String,
    packages: BTreeMap<String, Package>,
}

fn argument<'a>(args: &'a [String], index: usize, name: &str) -> Result<&'a str, Error> {
    args.get(index)
        .map(String::as_str)
        .ok_or_else(|| format!("Missing {name}").into())
}

fn base_version(value: &str) -> Result<Version, Error> {
    Version::from_str(value).map_err(Into::into)
}

fn channel(value: &str) -> Result<Channel, Error> {
    match value {
        "stable" => Ok(Channel::Stable),
        "nightly" => Ok(Channel::Nightly),
        _ => Err("Channel must be stable or nightly".into()),
    }
}

fn release_build(args: &[String]) -> Result<(Build, &str), Error> {
    let channel = channel(argument(args, 2, "channel")?)?;
    let version = base_version(argument(args, 3, "base version X.Y.Z")?)?;
    let sequence = argument(args, 4, "sequence")?.parse()?;
    let revision = argument(args, 5, "nightly revision")?.parse()?;
    let commit = argument(args, 6, "commit SHA")?;
    if commit.len() != 40
        || !commit
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    {
        return Err("Commit must be a lowercase 40-hex Git SHA".into());
    }
    // A fixed Android code base preserves monotonicity of installed updates.
    let build = Build::new(
        version,
        channel,
        sequence,
        revision,
        DEFAULT_ANDROID_VERSION_CODE_BASE,
    )?;
    Ok((build, commit))
}

fn filename(build: Build, core: bool) -> String {
    let suffix = if core {
        "-android-core.apk"
    } else {
        "-android.apk"
    };
    let version = build.version.to_string();
    match build.channel {
        Channel::Stable => format!("IrisLiveSTT-{version}{suffix}"),
        Channel::Nightly => format!("IrisLiveSTT-nightly-{version}.{}{suffix}", build.revision),
    }
}

fn describe(build: Build, commit: &str) -> Result<(), Error> {
    let mut out = io::stdout();
    writeln!(out, "APP_RELEASE_VERSION={}", build.version)?;
    writeln!(out, "APP_RELEASE_CHANNEL={}", build.channel.as_str())?;
    writeln!(out, "APP_RELEASE_SEQUENCE={}", build.sequence)?;
    writeln!(out, "APP_RELEASE_REVISION={}", build.revision)?;
    writeln!(
        out,
        "APP_ANDROID_VERSION_CODE={}",
        build.android_version_code
    )?;
    writeln!(out, "APP_RELEASE_COMMIT={commit}")?;
    writeln!(out, "APP_RELEASE_TAG={}", build.release_tag())?;
    writeln!(out, "APP_RELEASE_DISPLAY={}", build.display())?;
    Ok(())
}

fn digest(path: &Path) -> Result<(u64, String), Error> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut length: u64 = 0;
    let mut buffer = [0; 16384];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        length = length
            .checked_add(u64::try_from(count)?)
            .ok_or("File size overflow")?;
        if length > MAX_APK {
            return Err("APK exceeds release size limit".into());
        }
        hasher.update(&buffer[..count]);
    }
    if length == 0 {
        return Err("Empty APK".into());
    }
    Ok((length, format!("{:x}", hasher.finalize())))
}

fn package(build: Build, name: String, path: &str) -> Result<Package, Error> {
    if !Path::new(path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("apk"))
    {
        return Err("Expected signed APK path".into());
    }
    let (size, sha256) = digest(Path::new(path))?;
    Ok(Package {
        name,
        size,
        sha256,
        version_code: Some(build.android_version_code),
    })
}

fn windows_package(build: Build, path: &str) -> Result<Package, Error> {
    let version = build.version.to_string();
    let expected = match build.channel {
        Channel::Stable => format!("IrisLiveSTT-{version}-windows-x64-setup.exe"),
        Channel::Nightly => {
            format!(
                "IrisLiveSTT-nightly-{version}.{}-windows-x64-setup.exe",
                build.revision
            )
        }
    };
    if Path::new(path).file_name().and_then(|name| name.to_str()) != Some(&expected) {
        return Err("Windows installer name differs from the release identity".into());
    }
    let (size, sha256) = digest(Path::new(path))?;
    Ok(Package {
        name: expected,
        size,
        sha256,
        version_code: None,
    })
}

fn manifest(
    build: Build,
    commit: &str,
    paths: [&str; 3],
    windows: Option<&str>,
) -> Result<(), Error> {
    let mut packages = BTreeMap::new();
    packages.insert(
        "android".to_owned(),
        package(build, filename(build, false), paths[0])?,
    );
    packages.insert(
        "android-core".to_owned(),
        package(build, filename(build, true), paths[1])?,
    );
    if let Some(path) = windows {
        packages.insert("windows-x86_64".to_owned(), windows_package(build, path)?);
    }
    let payload = Manifest {
        schema: 3,
        version: build.version.to_string(),
        channel: build.channel.as_str(),
        sequence: build.sequence,
        commit: commit.to_owned(),
        packages,
    };
    let bytes = serde_json::to_vec(&payload)?;
    if bytes.len() > MAX_MANIFEST {
        return Err("Release manifest too large".into());
    }
    fs::write(paths[2], bytes)?;
    Ok(())
}

fn run() -> Result<(), Error> {
    let args: Vec<String> = env::args().collect();
    let operation = argument(&args, 1, "plan|manifest")?;
    let (build, commit) = release_build(&args)?;
    match operation {
        "plan" if args.len() == 7 => describe(build, commit),
        "manifest" if matches!(args.len(), 10 | 11) => {
            let full = argument(&args, 7, "full APK")?;
            let core = argument(&args, 8, "core APK")?;
            let output = argument(&args, 9, "manifest output path")?;
            manifest(build, commit, [full, core, output], args.get(10).map(String::as_str))
        }
        _ => Err("Usage: release plan <channel> <X.Y.Z> <sequence> <revision> <sha>; or manifest <same> <full.apk> <core.apk> <output.json> [windows-setup.exe]".into()),
    }
}

fn main() {
    if let Err(message) = run() {
        let result = writeln!(io::stderr(), "Release identity error: {message}");
        if result.is_err() {
            std::process::exit(2);
        }
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn produces_expected_asset_names() -> Result<(), &'static str> {
        let v = "1.1.1".parse()?;
        let nightly = Build::new(
            v,
            Channel::Nightly,
            100,
            4,
            DEFAULT_ANDROID_VERSION_CODE_BASE,
        )?;
        let stable = Build::new(
            v,
            Channel::Stable,
            100,
            0,
            DEFAULT_ANDROID_VERSION_CODE_BASE,
        )?;
        assert_eq!(
            filename(nightly, false),
            "IrisLiveSTT-nightly-1.1.1.4-android.apk"
        );
        assert_eq!(
            filename(nightly, true),
            "IrisLiveSTT-nightly-1.1.1.4-android-core.apk"
        );
        assert_eq!(filename(stable, false), "IrisLiveSTT-1.1.1-android.apk");
        assert_eq!(filename(stable, true), "IrisLiveSTT-1.1.1-android-core.apk");
        Ok(())
    }
}
