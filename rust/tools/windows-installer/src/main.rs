#![cfg_attr(windows, windows_subsystem = "windows")]
//! Native Windows installation maintenance helper. No console during setup.
#[cfg(windows)]
mod native;
use iris_live_stt_windows_installer::{
    DownloadedInstaller, InstalledIdentity, META, OWNED, OwnedManifest, PRODUCT, TARGET,
    WindowsUpdateFeed, digest, load, save, stage,
    transaction::{ApplyOutcome, begin, commit, recover, verify_managed},
    verify,
};
use std::{
    env,
    io::{self, Write},
    path::PathBuf,
};

type Error = Box<dyn std::error::Error>;

fn argument(args: &[String], index: usize) -> Result<&str, Error> {
    args.get(index)
        .map(String::as_str)
        .ok_or_else(|| "Missing Windows installer argument".into())
}

fn run() -> Result<(), Error> {
    let args: Vec<String> = env::args().collect();
    let operation = argument(&args, 1)?;
    let root = PathBuf::from(argument(&args, 2)?);
    match operation {
        "stage" if args.len() == 8 => stage_identity(&args, &root)?,
        "verify" if matches!(args.len(), 3 | 4) => {
            let identity = verify_managed(&root)?;
            if let Some(expected_channel) = args.get(3)
                && identity.channel != *expected_channel
            {
                return Err("Uninstaller channel does not match the managed installation".into());
            }
            let _ = writeln!(
                io::stdout(),
                "Windows installation checksums match manifest"
            );
        }
        "install" if args.len() == 6 => install_payload(&args, &root)?,
        "close" if args.len() == 3 => {
            #[cfg(windows)]
            {
                native::close_installed(&root)?;
                let _ = writeln!(io::stdout(), "IRIS_APP_CLOSED");
            }
            #[cfg(not(windows))]
            return Err("Process shutdown is available only on Windows".into());
        }
        "await-launch" if args.len() == 3 => {
            #[cfg(windows)]
            native::await_launch(&root)?;
            #[cfg(not(windows))]
            return Err("Process launch verification requires Windows".into());
        }
        "commit" if args.len() == 3 => {
            if root.join(".iris-install-transaction").exists() {
                commit(&root)?;
            } else {
                let identity: InstalledIdentity = load(&root.join(META))?;
                identity.validate()?;
            }
            let _ = writeln!(io::stdout(), "IRIS_SETUP_COMMITTED");
        }
        "recover" if args.len() == 3 => {
            let outcome = recover(&root)?;
            let _ = writeln!(io::stdout(), "IRIS_SETUP_RECOVERY: {outcome:?}");
        }
        "feed" if args.len() == 4 => stage_feed(&root, argument(&args, 3)?)?,
        "verify-feed" if args.len() == 4 => verify_feed(&root, argument(&args, 3)?)?,
        _ => {
            return Err(
                "Usage: stage <dir> <channel> <X.Y.Z> <sequence> <revision> <commit>; verify <dir>; feed <dir> <setup.exe>; verify-feed <dir> <setup.exe>; install <payload> <destination> <channel> <install|update>; close <destination>; await-launch <destination>; commit <destination>; recover <destination>".into(),
            );
        }
    }
    Ok(())
}

fn install_payload(args: &[String], root: &std::path::Path) -> Result<(), Error> {
    let destination = PathBuf::from(argument(args, 3)?);
    let channel = argument(args, 4)?;
    let manifest: OwnedManifest = load(&root.join(OWNED))?;
    if !matches!(channel, "stable" | "nightly") || manifest.identity.channel != channel {
        return Err("Installer channel does not match the setup payload".into());
    }
    let update = match argument(args, 5)? {
        "update" => true,
        "install" => false,
        _ => return Err("Installer mode must be install or update".into()),
    };
    let status = begin(root, &destination, update)?;
    let text = if status == ApplyOutcome::Installed {
        "IRIS_SETUP_PENDING_COMMIT"
    } else {
        "IRIS_SETUP_ALREADY_INSTALLED"
    };
    let _ = writeln!(io::stdout(), "{text}");
    Ok(())
}

fn stage_identity(args: &[String], root: &std::path::Path) -> Result<(), Error> {
    let identity = InstalledIdentity {
        schema: 1,
        product: PRODUCT.to_owned(),
        target: TARGET.to_owned(),
        channel: argument(args, 3)?.to_owned(),
        version: argument(args, 4)?.to_owned(),
        sequence: argument(args, 5)?.parse()?,
        revision: argument(args, 6)?.parse()?,
        commit: argument(args, 7)?.to_owned(),
    };
    let manifest = stage(root, identity)?;
    save(&root.join(META), &manifest.identity)?;
    save(&root.join(OWNED), &manifest)?;
    let _ = writeln!(
        io::stdout(),
        "Windows installation metadata staged without publishing"
    );
    Ok(())
}

fn stage_feed(root: &std::path::Path, location: &str) -> Result<(), Error> {
    let identity: InstalledIdentity = load(&root.join(META))?;
    let owned: OwnedManifest = load(&root.join(OWNED))?;
    if identity != owned.identity {
        return Err("Installed metadata identity mismatch".into());
    }
    verify(root, &owned)?;
    let installer_path = PathBuf::from(location);
    let name = installer_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Missing installer filename")?
        .to_owned();
    let size = std::fs::metadata(&installer_path)?.len();
    let feed = WindowsUpdateFeed {
        schema: identity.schema,
        product: identity.product,
        target: identity.target,
        channel: identity.channel,
        version: identity.version,
        sequence: identity.sequence,
        revision: identity.revision,
        commit: identity.commit,
        installer: DownloadedInstaller {
            name,
            size,
            sha256: digest(&installer_path)?,
        },
    };
    feed.validate()?;
    feed.verify_download(&installer_path)?;
    save(&root.join("windows-update-manifest.json"), &feed)?;
    let _ = writeln!(
        io::stdout(),
        "Windows update manifest staged without publishing"
    );
    Ok(())
}

fn verify_feed(root: &std::path::Path, location: &str) -> Result<(), Error> {
    let feed: WindowsUpdateFeed = load(&root.join("windows-update-manifest.json"))?;
    feed.verify_download(std::path::Path::new(location))?;
    let _ = writeln!(io::stdout(), "Windows installer matches update manifest");
    Ok(())
}

fn main() {
    if let Err(message) = run() {
        let _ = writeln!(io::stderr(), "Windows installer metadata error: {message}");
        std::process::exit(1);
    }
}
