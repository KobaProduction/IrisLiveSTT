//! Optional tinyasr models, fetched only after a user's explicit request.
//!
//! The catalog is pinned to the same audited upstream commit as the bundled
//! models. A downloaded gzip is never installed until its decompressed TZF
//! format, exact byte count and SHA-256 match independently verified values.
use crate::ModelDirectory;
use flate2::read::GzDecoder;
use reqwest::{blocking::Client, redirect};
use std::time::Duration;

const SOURCE: &str = "e034289132667fa8e87dd8d474a4dc59d447b2dc";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AvailablePack {
    pub id: &'static str,
    pub languages: &'static str,
    pub compressed_bytes: u64,
    pub uncompressed_bytes: u64,
    pub sha256: &'static str,
}

/// Additional TZF3 models present in the pinned upstream tree, excluding the
/// two packs and VAD already shipped by Windows Setup.
pub const AVAILABLE: &[AvailablePack] = &[
    AvailablePack {
        id: "ar",
        languages: "AR · 12 variants",
        compressed_bytes: 31_301_696,
        uncompressed_bytes: 47_732_673,
        sha256: "0725f1c10bd87b891e3c29f6a36ef3fa9bcdb9341279b576b53509b9008b6b72",
    },
    AvailablePack {
        id: "en-es-it-pt",
        languages: "EN · ES · IT · PT",
        compressed_bytes: 32_201_841,
        uncompressed_bytes: 36_923_569,
        sha256: "93d31b5893148bc52012611ad0075fd84d1b51eee5b32bac8fca39fa1c8afdf3",
    },
    AvailablePack {
        id: "en-km",
        languages: "EN · KM",
        compressed_bytes: 30_127_841,
        uncompressed_bytes: 34_618_350,
        sha256: "5ab914b9d8e694ebfbb97483e732b0988ba2921baf4d36ce65f75182ca8d92d1",
    },
    AvailablePack {
        id: "fr-de",
        languages: "FR · DE",
        compressed_bytes: 32_274_593,
        uncompressed_bytes: 37_013_290,
        sha256: "18d414e8063fc51930fde88790432d1072043f8a23962c494371471d3cdbb4dc",
    },
    AvailablePack {
        id: "id-ms",
        languages: "ID · MS",
        compressed_bytes: 31_307_751,
        uncompressed_bytes: 37_020_915,
        sha256: "6cf71c6dff66da4e56b82cba4aa1b2042674cd3da3ba599e84e9fdf9b3533b3b",
    },
    AvailablePack {
        id: "uz",
        languages: "EN · UZ (3 variants)",
        compressed_bytes: 34_192_850,
        uncompressed_bytes: 39_151_265,
        sha256: "1d792a998e99f902e9fb5222efcbf9c0672bcd933f7b547f796dc5e29586058a",
    },
    AvailablePack {
        id: "zh",
        languages: "ZH-Hans · ZH-Hant",
        compressed_bytes: 37_248_441,
        uncompressed_bytes: 49_852_403,
        sha256: "77e634e6b16298862169df056b9f279dc9d4fd13f982eccc4f690c86a35e1bdd",
    },
];

/// Download and verify a pinned upstream model.
///
/// The source is fixed to a reviewed commit; merely listing models performs
/// no network request. No arbitrary URL or alternative host is accepted.
///
/// # Errors
/// HTTPS/HTTP, truncated archive, gzip, checksum, directory or collision error.
pub fn download(
    pack: &AvailablePack,
    models: &ModelDirectory,
    on_progress: impl FnMut(u64),
) -> Result<String, String> {
    let source = AVAILABLE
        .iter()
        .find(|candidate| candidate.id == pack.id && *candidate == pack)
        .ok_or("Unknown upstream model")?;
    let client = Client::builder()
        .user_agent("IrisLive/0.1 (user-requested model download)")
        .connect_timeout(Duration::from_secs(12))
        .timeout(Duration::from_mins(5))
        .redirect(redirect::Policy::none())
        .build()
        .map_err(|error| error.to_string())?;
    let url = format!(
        "https://raw.githubusercontent.com/dkaraush/tinyasr/{SOURCE}/models/{}.tzf.gz",
        source.id
    );
    let response = client
        .get(url)
        .send()
        .map_err(|error| error.to_string())?
        .error_for_status()
        .map_err(|error| error.to_string())?;
    if response
        .content_length()
        .is_some_and(|length| length != source.compressed_bytes)
    {
        return Err("Upstream model archive size differs from pinned metadata".into());
    }
    models
        .install_verified_stream(
            source.id,
            GzDecoder::new(response),
            source.uncompressed_bytes,
            source.sha256,
            on_progress,
        )
        .map_err(|error| error.detail)
}

#[cfg(test)]
mod tests {
    use super::{AVAILABLE, SOURCE};
    use std::collections::BTreeSet;

    #[test]
    #[ignore = "requires an explicit network request to the pinned upstream"]
    fn real_https_model_download_verified_without_touching_user_data() -> Result<(), String> {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "iris-upstream-download-test-{}-{stamp}",
            std::process::id()
        ));
        let models = crate::ModelDirectory::new(&root);
        let installed = super::download(&AVAILABLE[2], &models, |_| {});
        let result = installed.and_then(|name| {
            if name != "en-km.tzf" || !root.join(&name).is_file() {
                return Err("Downloaded model was not installed at the expected path".into());
            }
            Ok(())
        });
        let _ = std::fs::remove_dir_all(root);
        result
    }

    #[test]
    fn optional_catalog_has_unique_safe_names_and_pinned_hashes() {
        assert_eq!(SOURCE.len(), 40);
        let mut ids = BTreeSet::new();
        for pack in AVAILABLE {
            assert!(ids.insert(pack.id));
            assert!(pack.id.bytes().all(|c| c.is_ascii_lowercase() || c == b'-'));
            assert_eq!(pack.sha256.len(), 64);
            assert!(pack.sha256.bytes().all(|c| c.is_ascii_hexdigit()));
            assert!(pack.compressed_bytes > 1_000_000);
            assert!(pack.uncompressed_bytes > pack.compressed_bytes);
            assert!(pack.uncompressed_bytes < 128 * 1024 * 1024);
        }
    }
}
