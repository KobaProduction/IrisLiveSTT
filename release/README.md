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

One-time setup on a trusted machine with an authorized GitHub CLI user,
JDK and Python 3 (or use GitHub's Actions Secrets UI):

```bash
gh auth login
KOBA_SPEECH_ANDROID_SIGNING_DIR=/path/to/secure/android-signing bash release/configure-preview-signing.sh
```

The single Actions secret is `KOBA_SPEECH_ANDROID_SIGNING_KEY`, containing a
PKCS12 keystore (alias `tinyasr`) and its password as a JSON bundle. The local
private key and password remain outside the repository. No separate Actions
certificate variable is needed. CI verifies both APK signatures and that both
flavors use the same signing identity. Back up the keystore and its password;
replacing this secret with a different key breaks Android update compatibility.
The setup helper refuses to overwrite an existing secret or generate a new key
while the legacy `TINYASR_SIGNING_BUNDLE` secret still exists.

After the setup, an explicit `koba-v*` tag in the KobaProduction fork triggers
the APK build and publication. CI re-signs both APKs, verifies that both APK
flavors have the same signer, and publishes APKs and checksums. Missing signing
configuration
fails the release instead of silently publishing another debug-signed APK.

The first migration from an old debug-key build requires a one-time uninstall
and install (export needed data/models first). Future releases with the same
package ID, unchanged signing key and increasing versionCode can update normally.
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
