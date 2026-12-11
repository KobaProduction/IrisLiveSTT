# Iris Live STT — versioning, channels and signed updates

**Binding release contract, patterned after**
[`KobaProduction/Blazer`](https://github.com/KobaProduction/Blazer)
(`scripts/release-version.ps1`, `scripts/release-github.ps1`, `UpdateChannel`,
`UpdateFeed`, `AndroidUpdates`), adapted for two Iris Live STT Android flavors.

## Versions and release identity

- The canonical base is SemVer `X.Y.Z` from the Rust workspace `version = "X.Y.Z"` (reset to `1.1.1`).
- Stable is **`X.Y.Z · Stable`**, immutable Git tag **`vX.Y.Z`**. One stable per
  base version, no overwriting or republishing an existing stable tag/asset.
  The approved publisher marks Stable as GitHub's **latest** non-prerelease;
  the Android Stable updater reads `/releases/latest`. Nightly is never latest.
- Nightly displays **`Nightly X.Y.Z.N`**, `N` is the first-parent commit count
  from the commit introducing the current `X.Y.Z` base, **starting at 1**.
  One replaceable GitHub release/tag **`nightly`** stores the newest candidate,
  not one historical release per commit. Its manifest switches only after
  both signed APK variants are uploaded and verified.
- `sequence` is the global first-parent Git commit count. It must not decrease.
  Identity is `{version, channel, sequence, revision, full 40-hex commit}`.
- Android `versionCode = BASE + 2 * sequence + (stable ? 1 : 0)` with fixed
  `BASE=1000`, max `2,100,000,000`. The base cannot be overridden during
  packaging; it is fixed for the lifetime of this product. This leaves the historical preview-9 code `33` below new
  signed Android releases. Nightly and Stable do not share an update lineage.
- Channel-specific Android package IDs:

| Channel | Full | Core |
| --- | --- | --- |
| Stable | `dev.tinyasr.app` | `dev.tinyasr.app.core` |
| Nightly | `dev.tinyasr.app.nightly` | `dev.tinyasr.app.nightly.core` |
| Local development (debug-signed) | `dev.tinyasr.app.debug` | `dev.tinyasr.app.debug.core` |

The original package IDs **remain Stable**, preserving existing installed
app data and Android signing identity. Nightly and unsigned-for-release local
debug builds install side by side instead of trying to overwrite a signed
Stable/preview package. Development builds are not update-channel clients.

## Manifest and assets

Each published release contains one `release-manifest.json`, schema `3`:

```json
{
  "schema": 3,
  "version": "1.1.1",
  "channel": "nightly",
  "sequence": 45,
  "commit": "0000000000000000000000000000000000000000",
  "packages": {
    "android": {
      "name": "IrisLiveSTT-nightly-1.1.1.3-android.apk",
      "size": 50000000,
      "sha256": "<64 hex digits>",
      "version_code": 1090
    },
    "android-core": {
      "name": "IrisLiveSTT-nightly-1.1.1.3-android-core.apk",
      "size": 500000,
      "sha256": "<64 hex digits>",
      "version_code": 1090
    }
  }
}
```

This JSON is a **format example**, not a published release or actual digest.
For Stable, asset names use `IrisLiveSTT-1.1.1-android.apk` and
`IrisLiveSTT-1.1.1-android-core.apk`. Nightly assets use revision `N`.
The Rust release tool validates the channel/version/sequence/versionCode and
computes SHA-256 and exact sizes **from already signed APKs**. Reject absent,
empty or oversized assets. The updater validates the GitHub release channel,
manifest schema/commit, the GitHub asset metadata digest and the installed
Android package/signature/versionCode before passing the APK to Android's
installer for explicit confirmation.

## Delivery and migration boundary

The GitHub Actions secret name is now `ANDROID_RELEASE_SIGNING_BUNDLE`,
reported configured by the operator. The active release workflow no longer
references the old `KOBA_SPEECH_ANDROID_SIGNING_KEY` name. The bundle value
cannot be read through GitHub metadata; the APK signer validates the pinned
original certificate fingerprint for every release. Never regenerate or replace
the key, or use Android debug signing for Stable/Nightly. Because the package IDs
are channel-specific, updates stay in the installed channel. Existing
`koba-v2.2-voice-preview.*` tags represent the obsolete pre-reset Preview
line. Per operator decision, delete their GitHub releases and tags after the
new 1.1.1 release is published. Existing Preview 9 updater endpoints then
become unavailable; manually install a newly signed APK when migrating.

**Known upgrade gap:** the installed Preview 9 only discovers `koba-v*` tags,
`tinyasr-full-debug.apk` or `tinyasr-core-debug.apk`, and release asset URLs
under `KobaProduction/tinyasr`. Those exact contracts were verified by
compiling its immutable `koba-v2.2-voice-preview.9` Java `UpdateRules` source.
The new updater can discover `KobaProduction/IrisLiveSTT` and Stable `vX.Y.Z`. It
explicitly permits a *tagged legacy bridge* to move to the first Stable of the
same base version if versionCode and first-parent sequence increase, without
allowing replacement of an ordinary immutable Stable release.

`release/prepare-legacy-bridge.sh` stages **already signed** full and core
APKs for a new legacy tag (first candidate: `koba-v2.2-voice-preview.10`) using
the original expected filenames and `checksums.txt`. It fails closed unless
Android SDK `apksigner` and `apkanalyzer` confirm the pinned original signer,
existing Stable package IDs, exact `2.2` versionName and calculated monotonic
versionCode. The offline source/packaging simulation is exercised by
`scripts/check-legacy-bridge.sh`; it does not demonstrate a real APK build,
signature verification, GitHub release or installed-device upgrade.

**Historical transition constraint:** the operator has already renamed the
repository to `KobaProduction/IrisLiveSTT`, before any signed legacy bridge
was published. Preview 9 clients hard-code the previous repository URL and
filenames; redirects alone cannot guarantee acceptable release asset metadata.
The local bridge scripts remain as regression/migration-contract tools,
**not** an active path for old clients until a functioning compatibility
endpoint is separately established and device tested. Existing users may
need a manually downloaded APK bearing the original Android package ID and
signing certificate. No automatic migration or release publication is claimed.

**Two-branch release pipeline (operator authorized publication 2026-12-11):** active development moves
from `fix/offline-voice-input` to `main`. A separate `stable` branch owns
verified Stable promotions. `.github/workflows/releases.yml` is configured
to build and publish on pushes to `main` and `stable`; manual dispatch
may also publish the branch channel. `build.yml` builds debug APKs manually without release signing.
A `main` push intends one rolling Nightly. A `stable` push with a new
`X.Y.Z` builds the same Windows/Android candidates and creates immutable
`vX.Y.Z` only after all assets pass signing and integrity checks.
Stable first stages a draft, verifies SHA-256 of every remote asset and then
promotes it as the latest published release.
Windows x64 Setup, signed Android Full/Core, one shared schema-3 manifest,
exact SHA-256 and source commit are mandatory for publication; partial
cross-platform publication is rejected. The Stable tag is created only after
the validated artifacts exist, and may not be moved to another commit.
Nightly publication is serialized and stages the verified manifest before
advancing the rolling tag. A local mock GitHub-API test exercises paginated
asset listing and removal of superseded Iris-owned Nightly files. The newest
verified previous package set and its manifest backup are preserved for
in-flight downloads; other Nightly-owned assets are retained for at least one
hour from their GitHub upload time and are cleaned only after promotion of
the new manifest and tag. This is not a live GitHub publication receipt.

**Publication authorized:** push to `main` creates the first rolling Nightly
and exposes the Windows installer and signed Android APKs after successful
CI packaging. The Windows install/update/rollback runtime remains to be
checked by the operator with the actual installer; a CI build is not native
runtime acceptance.
If GitHub repository/organization release immutability is enabled, rolling
Nightly assets and tags cannot be replaced: check that policy before
arming Nightly. This CI contract is still untested on GitHub runners.
The obsolete `koba-v*` Preview releases are removed only as part of the
operator-authorized version reset; old Android installs require manual migration. GitHub cannot hide a published, publicly downloadable Nightly
prerelease from its Releases feed; one rolling release avoids producing one
new entry per commit.

## Local preflight

```sh
bash scripts/verify-rust.sh
bash scripts/check-release-contract.sh
bash scripts/check-release-git-identity.sh  # temporary local Git fixture only
bash scripts/check-release-workflows.sh
bash scripts/check-legacy-bridge.sh
# An explicit plan (example commit is test data, not a release):
cargo run --manifest-path rust/Cargo.toml --offline -p iris-live-stt-release -- \
  plan nightly 1.1.1 45 3 0000000000000000000000000000000000000000
```

Full Android build, native APK signing, manifest/APK verification and
actual in-app installation need separate validation before enabling
publication.

The legacy Preview 9 bridge path has source-level acceptance via
`scripts/check-legacy-bridge.sh`; actual release, device transition and
post-rename old-client compatibility are not accepted.

The public SHA-256 fingerprint of the current installed signing
identity is pinned in the signing script, without a separate certificate
Actions variable. Changing a workflow file locally is **not** release acceptance.

## Repository rename state

GitHub API confirms the repository now exists as `KobaProduction/IrisLiveSTT`.
The local Git origin has been updated to its new URL. The GitHub organization
`KobaProduction` is intentionally distinct from the user-facing publisher
`Koba Production`. The old Preview 9 release URL
`https://github.com/KobaProduction/tinyasr/releases/download/` remains an
**immutable legacy-client expectation**, not the current release endpoint.
The source-only migration does not publish artifacts or change installed
Android application IDs. Older clients may require manual migration.

## Windows x64 — local installer preparation (not released)

A local Windows release candidate follows the installed Blazer 0.2 Nightly
metadata format: `app-installation.json` (product/target/channel/version/
sequence/commit), `app-owned-files.json` (canonical relative file
paths and SHA-256), and a separate `windows-update-manifest.json` with the
installer digest. Rust code rejects traversal, duplicate file ownership,
unknown channels and cross-channel or downgrade updates. The tool computes
hashes from real payload bytes rather than trusting filenames.

The Windows release feed and installed metadata now retain a numeric Nightly `revision`,
rejecting decreasing `X.Y.Z.N` or conflicting commits at the same sequence.
The NSIS template in `installer/windows/iris-live-stt.nsi` installs `IrisLiveSTT.exe` under
`C:\Program Files\Koba Production\Iris Live STT` (Nightly: sibling `Iris Live STT Nightly`).
The immutable Windows product identity is `KobaProduction.ASR.Windows`,
independent of the display brand, and the neutral files are
`app-installation.json` and `app-owned-files.json`. Stable data stays under `%LOCALAPPDATA%\Koba Production\Iris Live STT`;
Nightly data is isolated under `%LOCALAPPDATA%\Koba Production\Iris Live STT Nightly`.
The installed channel comes from validated `app-installation.json`; uninstall
never recursively erases either directory.
The local `scripts/package-windows.ps1` script stages metadata, requires the
existing native Windows binary plus a separate Rust `IrisMaintenance.exe`
and pinned NSIS 3.13, and never uploads an artifact.
It stages two pinned full-model assets, `en-ru-uk.tzf` and
`silero_vad.onnx`, only after checking their exact sizes and SHA-256
against the shared `scripts/pinned-models.json` catalogue. This catalogue
is also read by staging and user-import preparation scripts.
GitHub Actions' Windows packaging job first fetches and verifies those
upstream packs from a fixed tinyasr revision. Setup stores them under
`Program Files/.../models`, separate from user-imported models in
`%LOCALAPPDATA%`. The Rust model store uses the installed pack as a
read-only fallback; an imported model of the same name takes precedence. Its NSIS front end embeds
the maintenance helper only for installation/uninstallation. The Rust component
verifies seven managed files (the executable, two model packs, licences and
installation metadata), backs up the old image, refuses unmanaged
nonempty destinations and cross-channel/downgrade updates, then records a
recoverable transaction. NSIS creates the uninstaller and registry state
before the Rust commit marker closes that transaction. On failure it requests
recovery and attempts to restore the prior uninstaller and version registration.
User-owned models and settings remain outside Program Files.

The release-feed layer now checks all three platform packages, their canonical
names, GitHub asset URL/state/size and SHA-256, source commit, sequence and
Nightly revision. A separate opt-in HTTPS transport with bounded downloads
has unit tests, as does a manual check/download use case with an injected
fake provider. These are preparation for in-app Windows updates, **not**
proof that the Windows GUI calls or installs an update.

The earlier Windows EXE build and GUI startup were verified on KOBA-LAPTOP
before these release changes. For the new NSIS transaction script, Linux
NSIS 3.08 compiled mocked Stable and Nightly fixture installers, including
the bundled model files, and the Rust maintenance CLI passed simulated
install/commit/upgrade/recovery with fault injection; 3.08 is **not** the
pinned NSIS 3.13 and those fixture installers contain no working application
executable or real model bytes.
**Not yet accepted:** compiling the new installer with pinned NSIS 3.13 on
Windows, actual install/uninstall/locked EXE/UAC/rollback, user-account
registry consistency, Authenticode signing, GitHub release transport on
Windows, protected update staging and installer launch from the app.
The Windows CLI and in-app updater are not production accepted. An observed Blazer
installation is evidence for its metadata layout, not proof of the complete
Blazer updater's internal source implementation.
