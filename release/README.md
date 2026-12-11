# Release asset notes

The scripts under `release/` build and attach a release. Nothing here is needed
to build the app.

```
release/make-release.sh    # historical upstream helper; blocked for KobaProduction
release/checksums.txt      # SHA-256 of every published file (generated)
```

## Iris Live STT signing and release channels

**Current status:** automatic two-branch release pipeline authorized for
publication by the operator on 2026-12-11. The previous
`koba-v2.2-voice-preview.*` is the retired Preview line; the operator has
requested its removal after publishing the replacement `1.1.1` channel.
The separate debug workflow is manual-only.
Read the binding [versioning and updates contract](../docs/releases.md).

The GitHub Actions signing secret is `ANDROID_RELEASE_SIGNING_BUNDLE`
(original PKCS12 keystore and password JSON bundle). The operator reports
it has been configured in the renamed repository. The active release workflow
uses only this neutral name; the historical
`KOBA_SPEECH_ANDROID_SIGNING_KEY` remains a reference to the old configuration
and must not be used by new releases. GitHub does not expose stored secret values.
`release/configure-signing-secret.sh` accepts a separately held original
bundle file, verifies the pinned certificate and uploads it under the neutral
name with authorized GitHub CLI credentials; it never creates a key.
The operator reports the neutral secret was added on GitHub after the
rename. Its value has not been read or independently compared with the
original signature here; the release signer always enforces the pinned
certificate digest.
The signer public SHA-256 identity is verified by `sign-android-apks.sh` against
its original fingerprint; this requires no separate GitHub variable.

The future release channels follow Blazer:

- **Stable:** `stable` branch promotion creates one immutable `vX.Y.Z`
  Git tag after validated packaging; display `X.Y.Z · Stable`.
- **Nightly:** `main` push targets one rolling `nightly` release,
  display `Nightly X.Y.Z.N`.
- Both use a verified `release-manifest.json`, schema 3, containing
  Windows x64 Setup and both Android APKs, byte sizes, SHA-256, commit,
  channel and Android versionCode.
- `versionCode = 1000 + 2 * first_parent_sequence + (stable ? 1 : 0)`.
  Stable retains the old Android `applicationId` and signer so installed
  users can eventually update without losing data. Nightly uses a separate
  package ID and installs side by side.

Source helpers:

```
release/sign-android-apks.sh  # zipalign, sign release APKs with existing key, verify signer
release/prepare-candidate.sh  # offline manifest+hash+filename staging
release/publish-github.sh     # branch-restricted publisher; rolling Nightly
release/publish-stable.sh     # unpublished Stable draft -> verified/latest release
release/nightly-assets.sh     # verified previous Nightly recovery and bounded cleanup
scripts/check-nightly-assets.sh # fake paginated GitHub-API cleanup regression
scripts/release-identity.sh  # read-only Git X.Y.Z/N/versionCode calculation
scripts/check-release-contract.sh  # synthetic local fixture test
```

The new `.github/workflows/releases.yml` is intended to build and publish
automatically on validated `main` (Nightly) or `stable` (Stable) pushes.
Manual dispatch runs the selected branch channel. Windows x64 NSIS Setup, with pinned EN/RU/UK and Silero VAD models,
and signed Android Full/Core artifacts are passed separately to one publisher;
it verifies a combined manifest before touching GitHub Releases. Unlike the
previous workflow, signed APKs are required for its build candidates even
in manual dry runs. The configured secret is never printed.
The publication job runs automatically on a successful branch build, without
additional flags. Stable candidates remain drafts until all four remote
assets pass hash/size checks. The installer will be validated after publication
on the operator's Windows machine.
A publicly downloadable Nightly cannot be hidden from the Releases feed;
a single rolling prerelease prevents per-commit release history clutter.
The Nightly publisher retains the immediately preceding complete release
package set, restores the newest verified backup manifest if necessary, and
removes only superseded Nightly-owned assets after a verified manifest/tag
promotion, with a minimum one-hour grace period based on GitHub asset
creation timestamps. A fake GitHub API regression test checks pagination and deletion
scope. Real GitHub publication/retry/recovery remains untested.

**Important installed-client gap:** Preview 9's old updater only finds legacy
`koba-v*` tags. It will not find the new Stable/Nightly scheme until one
separately accepted signed bridge release or direct user installation. No
migration release is being created during local development.

## Historical model assets

## Former preview assets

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
