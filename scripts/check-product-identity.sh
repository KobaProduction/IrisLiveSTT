#!/usr/bin/env bash
# Offline product/release identity check: branding may change; install IDs must not.
set -euo pipefail
cd "$(dirname "$0")/.."
for path in app/src/main/res/values/strings.xml app/src/main/res/values-ru/strings.xml; do
  grep -Fq '<string name="app_name">Iris Live STT</string>' "$path"
done
grep -Fq 'AppName => ("Iris Live STT", "Iris Live STT")' rust/src/presentation/shared/localization.rs
grep -Fq 'name = "IrisLiveSTT"' rust/src/platform/windows/Cargo.toml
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
# The display name, Windows installation ID and installer-owned files are distinct.
grep -Fq 'authors = ["Koba Production"]' rust/Cargo.toml
grep -Fq 'VIAddVersionKey "CompanyName" "Koba Production"' installer/windows/iris-live-stt.nsi
grep -Fq '"Publisher" "Koba Production"' installer/windows/iris-live-stt.nsi
grep -Fq 'InstallDir "$PROGRAMFILES64\Koba Production\${INSTALL_SUBDIR}"' installer/windows/iris-live-stt.nsi
grep -Fq 'pub const PRODUCT: &str = "KobaProduction.ASR.Windows";' rust/tools/windows-installer/src/lib.rs
grep -Fq 'pub const META: &str = "app-installation.json";' rust/tools/windows-installer/src/lib.rs
grep -Fq 'pub const OWNED: &str = "app-owned-files.json";' rust/tools/windows-installer/src/lib.rs
grep -Fq '.join("Koba Production")' rust/src/platform/windows/desktop.rs
grep -Fq 'data_subdir(channel.as_deref())' rust/src/platform/windows/desktop.rs
grep -Fq '"Iris Live STT Nightly"' rust/src/platform/windows/desktop.rs
# Confirm the current renamed GitHub release endpoint while retaining old
# Android application IDs for installed Stable clients.
# The updater binds to the confirmed renamed GitHub release repository.
grep -Fq "github.repository == 'KobaProduction/IrisLiveSTT'" .github/workflows/releases.yml
grep -Fq 'https://api.github.com/repos/KobaProduction/IrisLiveSTT/releases/' app/src/main/java/dev/tinyasr/app/ReleaseUpdater.java
# Only the neutral signing secret is consumed; the historical name is not required.
grep -Fq 'secrets.ANDROID_RELEASE_SIGNING_BUNDLE' .github/workflows/releases.yml
if rg -n 'Koba Speech|KobaSpeech' app/src/main/res rust/src/presentation; then
  echo 'Legacy product name is still visible to Iris Live STT users' >&2
  exit 1
fi
echo 'Iris Live STT branding and immutable installed identities: source checks passed'
