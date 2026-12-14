# Iris Live — build numbers and publication

## Canonical version

**Base release line: `0.1`.** The Cargo workspace records `version = "0.1.0"`
as a fixed marker, not as the published application version. The first
first-parent Git commit introducing that marker publishes **`0.1.1`**; each
later first-parent commit increases the third and final number by one:
`0.1.2`, `0.1.3`, etc. No four-component product versions exist.

`scripts/release-identity.sh` resolves the same version for a given commit
in both channels, without hand-editing the number. The release identity is
`{version: "X.Y.N", channel, sequence: N, revision, full Git commit}`.
The internal revision is `N` for Nightly, `0` for Stable; it is **never**
appended to the visible version or artifact filename. Before `N=1000`,
update the two-component base line.

Signed Android versionCode is derived independently: **Nightly `2*N`,
Stable `2*N+1`**. This sequence deliberately starts from a clean installation,
not any previous APK. Stable and Nightly have distinct Android package IDs
and separate update feeds.

## Branch behavior

- **main** — every successful push builds signed Android Full/Core APKs and
  Windows x64 NSIS Setup, then promotes the one **rolling**
  prerelease tagged `nightly`. Its visible title is `Nightly 0.1.N`.
  The release holds **exactly four** current files: one Windows Setup,
  two signed Android APKs and `release-manifest.json`. After publishing
  a new build, the publisher removes **all** old Nightly assets,
  historical APKs, old installers and staging/backup manifests.
  Nightly is never marked GitHub `latest`.
- **stable** — promoting a selected source commit to the `stable` branch
  builds the same Windows and Android candidates. Publication uses a draft
  first, checks all remote assets, then publishes an **immutable** permanent
  `v0.1.N` GitHub release. Every Stable release remains downloadable with
  its own binaries and is never overwritten. The most recent Stable is
  GitHub `latest`.

Before updating `main` or `stable`, push the **same local HEAD** to
`refs/heads/ci/main/<full-40-character-SHA>` or
`refs/heads/ci/stable/<full-40-character-SHA>` respectively. These validation
refs are not development branches: code still changes directly on `main`.
The ordinary release workflow runs its full Linux preflight, Windows MSVC
build/tests/Clippy/NSIS installer acceptance, Android ARM64 build/Gradle/signing,
and combined release-manifest/hash verification on the candidate. It skips
publication and archive cleanup. The tracked `pre-push` refuses `main`/`stable`
unless GitHub confirms that all four jobs finished successfully for the exact
commit and that the publishing step was skipped. The candidate must be checked
before the release push; CI on the release branch reruns those same gates.
This prevents known failing candidates from entering the release branch under
normal Git usage. It does not replace GitHub branch protections against
administrative/API bypass, nor does it guarantee that external services or
runner availability can never fail later.

No feature-branch build is a public release. The debug workflow is
manual-only. There is no `IRIS_RELEASES_ENABLED`, manual `publish`, or
additional activation flag.

A public GitHub release cannot be hidden from the Releases view.
The single rolling Nightly occupies only one prerelease entry. GitHub
Actions intermediate upload archives are deleted following successful
publication; CI logs may remain as workflow history.

## Files and integrity

Each published release includes schema-3 `release-manifest.json`. Example
for the initial Nightly (values are illustrative):

```json
{
  "schema": 3,
  "version": "0.1.1",
  "channel": "nightly",
  "sequence": 1,
  "commit": "0000000000000000000000000000000000000000",
  "packages": {
    "android": {
      "name": "IrisLive-nightly-0.1.1-android.apk",
      "size": 50000000,
      "sha256": "<64 lowercase hex characters>",
      "version_code": 2
    },
    "android-core": {
      "name": "IrisLive-nightly-0.1.1-android-core.apk",
      "size": 500000,
      "sha256": "<64 lowercase hex characters>",
      "version_code": 2
    },
    "windows-x86_64": {
      "name": "IrisLive-nightly-0.1.1-windows-x64-setup.exe",
      "size": 50000000,
      "sha256": "<64 lowercase hex characters>"
    }
  }
}
```

Stable equivalents are `IrisLive-0.1.1-android.apk`,
`IrisLive-0.1.1-android-core.apk`,
`IrisLive-0.1.1-windows-x64-setup.exe`, and tag `v0.1.1`.
Filenames, SHA-256, byte sizes, Git commit and Android versionCode must all
agree before publication. Android validates its installed signer, package ID
and channel before offering an explicitly requested update.

The Android signing secret is `ANDROID_RELEASE_SIGNING_BUNDLE`, containing
the original signing certificate. The signing script validates its pinned
certificate fingerprint. The keystore is not regenerated or disclosed.

Windows Setup uses the NSIS Welcome → License → Directory → Startup options
→ Install → Finish wizard. Installation begins only after the user
selects/confirms a folder. The installer offers autostart at Windows sign-in through the native
HKLM Run registry value and an optional first launch into the notification
area. It does not invoke PowerShell scripts during setup/uninstall.
The chosen folder is recorded under the channel-specific Windows uninstall key;
manual upgrades reuse it. The on-demand Windows Settings updater checks the
installed release channel and GitHub asset digests, downloads the verified
Setup without blocking the GUI, then requests UAC and invokes
`/S /UPDATE /RESTART` so the user need only confirm elevation for an in-place
update, followed by a fresh unelevated tray launch through the native
StdUtils NSIS/Explorer ShellDispatch bridge. The installer verifies that the
expected user-session process appeared, otherwise shows a launch warning. Uninstall
closes the exact running Iris executable in its Windows session before
removing verified owned files. If a process
cannot close normally, neither installation nor removal forcibly kills it.
The uninstall command is bound to the original registered directory.
See [the full Blazer installer comparison](windows-installer-parity.md),
including intentional differences and remaining native acceptance boundaries.

Windows Setup includes the Rust maintenance helper and pinned
`en-ru-uk.tzf` plus `silero_vad.onnx` models. Windows installs Stable and
Nightly in separate Program Files directories. User-imported models and
settings remain outside the installed files and are never deleted by Setup.
The installer uses a recovery journal before replacing its owned files.

## Clean reset

The operator requested a **fresh release system**. Earlier versions,
Preview releases, and migration/bridge code are not supported. Reinstall
both Windows and Android applications from the new Stable/Nightly packages;
the old installation's updater is not a migration path. Only the current
`nightly` tag and permanent `v0.1.N` Stable tags belong in GitHub Releases.

## Development and acceptance

```sh
bash scripts/verify-local.sh
bash scripts/check-release-git-identity.sh
bash scripts/check-nightly-assets.sh
```

Published Windows Setup must still be exercised on native Windows for
installation, update, user permissions, rollback and uninstall behavior.
Source and CI build success alone do not claim those runtime checks.
