//! Explicit, bounded GitHub release transport for opt-in desktop updates.
//!
//! Pure release-channel and SHA-256 policy is owned by the Windows metadata
//! library; this adapter handles TLS, redirects and bounded file writes only.
use reqwest::{
    Url,
    blocking::{Client, Response},
    redirect,
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    path::Path,
    time::Duration,
};

fn trusted(url: &Url) -> bool {
    url.scheme() == "https"
        && matches!(
            url.host_str(),
            Some(
                "api.github.com"
                    | "github.com"
                    | "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
            )
        )
}

fn client() -> Result<Client, String> {
    Client::builder()
        .user_agent("IrisLiveSTT/1.1.1 (on-demand Windows update)")
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_mins(5))
        .redirect(redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 5 {
                attempt.error("Too many release-asset redirects")
            } else if trusted(attempt.url()) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|error| error.to_string())
}

fn request(url: &str) -> Result<Option<Response>, String> {
    let source = Url::parse(url).map_err(|error| error.to_string())?;
    if !trusted(&source) {
        return Err("Update request host or HTTPS scheme is not trusted".into());
    }
    let response = client()?
        .get(source)
        .header("Accept", "application/vnd.github+json")
        .header("Cache-Control", "no-cache")
        .send()
        .map_err(|error| error.to_string())?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !response.status().is_success() {
        return Err(format!(
            "GitHub update request failed: HTTP {}",
            response.status()
        ));
    }
    Ok(Some(response))
}

/// Retrieve at most the allowed number of metadata bytes, never audio.
///
/// # Errors
/// Invalid URL or redirection, transport failure or oversized response.
pub fn get_bytes(url: &str, max_bytes: usize) -> Result<Option<Vec<u8>>, String> {
    let Some(response) = request(url)? else {
        return Ok(None);
    };
    let mut buffer = Vec::new();
    response
        .take(u64::try_from(max_bytes).map_err(|e| e.to_string())? + 1)
        .read_to_end(&mut buffer)
        .map_err(|e| e.to_string())?;
    if buffer.len() > max_bytes {
        return Err("GitHub update metadata exceeds the configured bound".into());
    }
    Ok(Some(buffer))
}

fn hash_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut digest = Sha256::new();
    let mut chunk = [0u8; 16384];
    loop {
        let n = file.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        digest.update(&chunk[..n]);
    }
    Ok(format!("{:x}", digest.finalize()))
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn stage_response(
    response: Response,
    destination: &Path,
    expected_size: u64,
    expected_sha: &str,
) -> Result<(), String> {
    let mut temporary = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(destination)
        .map_err(|e| e.to_string())?;
    let result = std::io::copy(&mut response.take(expected_size + 1), &mut temporary)
        .map_err(|e| e.to_string());
    let outcome = result.and_then(|size| {
        if size != expected_size {
            return Err("Downloaded installer size differs from release manifest".into());
        }
        temporary.sync_all().map_err(|e| e.to_string())
    });
    drop(temporary);
    if let Err(failure) = outcome {
        let _ = fs::remove_file(destination);
        return Err(failure);
    }
    match hash_file(destination) {
        Ok(actual) if actual == expected_sha => Ok(()),
        Ok(_) => {
            let _ = fs::remove_file(destination);
            Err("Downloaded installer SHA-256 differs from release manifest".into())
        }
        Err(error) => {
            let _ = fs::remove_file(destination);
            Err(format!("Could not verify staged installer: {error}"))
        }
    }
}

/// Download an installer to a newly-created file in an approved directory.
///
/// The caller provides the URL, size and digest from an already verified
/// release manifest. An existing user file is never overwritten.
///
/// # Errors
/// Unsafe destination/URL, missing asset, size mismatch, hash mismatch or I/O.
pub fn download_verified(
    url: &str,
    destination: &Path,
    expected_size: u64,
    expected_sha: &str,
) -> Result<(), String> {
    if expected_size == 0 || expected_size > 256 * 1024 * 1024 || !valid_sha256(expected_sha) {
        return Err("Invalid Windows installer size or SHA-256".into());
    }
    let parent = destination
        .parent()
        .ok_or("Missing staged download parent")?;
    let parent_type = fs::symlink_metadata(parent)
        .map_err(|e| e.to_string())?
        .file_type();
    if !parent_type.is_dir() || parent_type.is_symlink() || destination.exists() {
        return Err("Staged installer path is occupied or not a safe directory".into());
    }
    let response = request(url)?.ok_or("Published Windows installer was not found")?;
    stage_response(response, destination, expected_size, expected_sha)
}

#[cfg(test)]
mod tests {
    use super::{trusted, valid_sha256};
    use reqwest::Url;

    #[test]
    fn only_approved_https_release_hosts_are_accepted() -> Result<(), String> {
        for url in [
            "https://api.github.com/repos/KobaProduction/IrisLiveSTT/releases/latest",
            "https://github.com/KobaProduction/IrisLiveSTT/releases/download/nightly/example",
            "https://release-assets.githubusercontent.com/fake",
        ] {
            let url = Url::parse(url).map_err(|error| error.to_string())?;
            assert!(trusted(&url), "Rejected {url}");
        }
        for url in [
            "http://github.com/download",
            "https://github.com.evil.example/download",
            "https://example.com/installer.exe",
            "file:///C:/Windows/explorer.exe",
        ] {
            let url = Url::parse(url).map_err(|error| error.to_string())?;
            assert!(!trusted(&url), "Accepted {url}");
        }
        assert!(valid_sha256(&"a".repeat(64)));
        assert!(!valid_sha256(&"A".repeat(64)));
        Ok(())
    }
}
