#!/usr/bin/env bash
# Offline product identity check: clean Iris Live branding, no old product aliases.
set -euo pipefail
cd "$(dirname "$0")/.."
for path in app/src/main/res/values/strings.xml app/src/main/res/values-ru/strings.xml; do
  grep -Fq '<string name="app_name">Iris Live</string>' "$path"
done
grep -Fq 'AppName => ("Iris Live", "Iris Live")' rust/src/presentation/shared/localization.rs
grep -Fq 'name = "IrisLive"' rust/src/platform/windows/Cargo.toml
grep -Fq 'name = "iris_live_stt_android"' rust/src/platform/android/Cargo.toml
grep -Fq 'System.loadLibrary("iris_live_stt_android")' rust/src/platform/android/packaging/java/dev/tinyasr/app/RustSpeechBridge.java
for part in Channel Delivery Commit Sequence Revision; do
  grep -Fq "appRelease${part}:" app/build.gradle
  grep -Fq "\${appRelease${part}}" app/src/main/AndroidManifest.xml
done
# The installed Android package identities and original signer must survive the rename.
grep -Fq 'applicationId = "dev.tinyasr.app${channelSuffix}"' app/build.gradle
grep -Fq 'return "dev.tinyasr.app"' app/src/main/java/dev/tinyasr/app/UpdateRules.java
grep -Fq 'expected_signer=' release/sign-android-apks.sh
# The display name, Windows installation ID and installer-owned files are consistent.
grep -Fq 'authors = ["Koba Production"]' rust/Cargo.toml
grep -Fq 'VIAddVersionKey "CompanyName" "Koba Production"' installer/windows/iris-live-stt.nsi
grep -Fq '"Publisher" "Koba Production"' installer/windows/iris-live-stt.nsi
grep -Fq 'InstallDir "$PROGRAMFILES64\Koba Production\${INSTALL_SUBDIR}"' installer/windows/iris-live-stt.nsi
grep -Fq 'pub const PRODUCT: &str = "KobaProduction.IrisLive.Windows";' rust/tools/windows-installer/src/lib.rs
grep -Fq 'pub const META: &str = "app-installation.json";' rust/tools/windows-installer/src/lib.rs
grep -Fq 'pub const OWNED: &str = "app-owned-files.json";' rust/tools/windows-installer/src/lib.rs
grep -Fq '.join("Koba Production")' rust/src/platform/windows/desktop.rs
grep -Fq 'data_subdir(channel.as_deref())' rust/src/platform/windows/desktop.rs
grep -Fq '"Iris Live Nightly"' rust/src/platform/windows/desktop.rs
# Keep the stable Android package IDs and original signing certificate;
# their identities are not user-visible display branding.
# The updater binds to the confirmed renamed GitHub release repository.
grep -Fq "github.repository == 'KobaProduction/IrisLiveSTT'" .github/workflows/releases.yml
grep -Fq 'https://api.github.com/repos/KobaProduction/IrisLiveSTT/releases/' app/src/main/java/dev/tinyasr/app/ReleaseUpdater.java
# Only the neutral signing secret is consumed; the historical name is not required.
grep -Fq 'secrets.ANDROID_RELEASE_SIGNING_BUNDLE' .github/workflows/releases.yml
if grep -R -n -E 'Koba Speech|KobaSpeech' app/src/main/res rust/src/presentation; then
  echo 'Legacy product name is still visible to Iris Live users' >&2
  exit 1
else
  status=$?
  if [[ $status -ne 1 ]]; then
    echo 'Could not verify legacy product names' >&2
    exit "$status"
  fi
fi
echo 'Iris Live display names, fresh Windows identity and Android signer: source checks passed'
