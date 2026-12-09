# Release asset notes

The scripts under `release/` build and attach a release. Nothing here is needed
to build the app.

```
release/make-release.sh    # historical upstream helper; blocked for KobaProduction
release/checksums.txt      # SHA-256 of every published file (generated)
```

## KobaProduction preview releases

The first two previews used fresh runner debug keys, so Android cannot update
one over the other. The APKs also shared versionCode 4. Starting with 2.2,
preview releases must use a persistent signing key and a versionCode derived
from the increasing CI run number (offset by 4).

One-time setup on a trusted machine with an authorized GitHub CLI user login,
JDK, Python 3 and standard shell tools:

```bash
gh auth login
bash release/configure-preview-signing.sh
```

The script generates a PKCS12 key only if no previous configuration exists,
stores the encrypted keystore and its password outside the repository in a
private local directory (default ~/.config/tinyasr/signing), uploads a bundle
to the repository Actions secret `TINYASR_SIGNING_BUNDLE`, and pins its public
certificate SHA-256 in Actions variable `TINYASR_SIGNING_CERT_SHA256`. Back up
the keystore and password securely; do not commit them. Existing signing
configuration is never overwritten by the helper. A remote secret without a
certificate pin must be recovered manually; the helper will not guess its
identity. An existing local PKCS12 key (alias tinyasr) and password can be
activated using TINYASR_SIGNING_DIR to select its directory; KEYTOOL can
select an installed keytool executable. It needs repository
permissions to read and configure Actions secrets and variables.

After the setup, an explicit `koba-v*` tag in the KobaProduction fork triggers
the APK build and publication. CI re-signs both APKs, checks each signer against
the pinned certificate and publishes individual APKs, checksums and the
public signing certificate digest. Missing or mismatched signing configuration
fails the release instead of silently publishing another debug-signed APK.

The first migration from an old debug-key build requires a one-time uninstall
and install (export needed data/models first). Future releases with the same
package ID, pinned certificate and increasing versionCode can update normally.
CI artifacts from ordinary non-tag pushes remain test builds with temporary
debug signing and must not be used to update installed preview releases.

## What a release contains

| Asset | Notes |
|---|---|
| `tinyasr-core-debug.apk` | engine only; import packs yourself |
| `tinyasr-full-debug.apk` | engine + `en-fa`, `en-ru-uk`, `silero_vad.onnx` |
| `en.tzf` (`en-ru-uk`) | en, ru, uk |
| `es.tzf` (`en-es-it-pt`) | en, es, it, pt |
| `fa.tzf` (`en-fa`) | en, fa |
| `uz.tzf` (`en-ru-uz`) | en, ru, uz |
| `km.tzf` (`en-km`) | en, km |
| `silero_vad.onnx` | required by the engine |
| `tinylid.bin` | optional, Telegram's language ID |
| `checksums.txt` | SHA-256 of the files above |

Every language pack carries English as its first language, so a `core` install
needs only one `*.tzf` plus `silero_vad.onnx` to be useful. Pack sizes and
hashes are documented in [`docs/MODELS.md`](../docs/MODELS.md).

## A note on the packs

The packs are Telegram documents ("transcription models"), served over MTProto.
They are attached here so the app is usable without a Telegram account. If you
run the release yourself, decide whether that is acceptable for your audience;
the alternative is to ship only
[`docs/download_models.py`](../docs/download_models.py) and have users fetch
them with their own account.
