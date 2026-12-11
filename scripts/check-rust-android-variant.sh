#!/usr/bin/env bash
# Offline boundary check: Rust preview may not replace existing APK variants.
# Full Java/Gradle and device compilation are separate acceptance levels.
set -euo pipefail
cd "$(dirname "$0")/.."
main=app/src/main/AndroidManifest.xml
preview=app/src/rustPreview/AndroidManifest.xml
bridge=rust/src/platform/android/bridge.rs
android=rust/src/platform/android/core.rs
packing=rust/src/platform/android/packaging/java/dev/tinyasr/app

test -s "$preview"
grep -Fq 'rustPreview {' app/build.gradle
grep -Fq "applicationIdSuffix '.rustpreview'" app/build.gradle
grep -Fq "java.srcDir '../rust/src/platform/android/packaging/java'" app/build.gradle
grep -Fq "jniLibs.srcDir '../rust/target/android-jnilibs'" app/build.gradle
if grep -Fq '.RustSpeechActivity' "$main"; then
  echo 'Rust preview was incorrectly inserted into production manifest' >&2
  exit 1
fi
grep -Fq '.RustSpeechActivity' "$preview"
grep -Fq 'tools:node="replace"' "$preview"
grep -Fq 'android.intent.action.SEND' "$preview"
grep -Fq 'android.intent.action.VIEW' "$preview"
grep -Fq 'android.intent.category.LAUNCHER' "$preview"
for name in RustSpeechBridge IrisLiveSTTEguiNative IrisLiveSTTEguiSurface IrisLiveSTTEguiRenderer RustSpeechActivity RustSpeechAudio; do
  test -s "$packing/$name.java" || { echo "Missing Android preview adapter: $name" >&2; exit 1; }
done
grep -Fq 'let models = ModelDirectory::new(storage.join("tinyasr"))' "$android"
grep -Fq 'new File(context.getFilesDir(), "tinyasr")' app/src/main/java/dev/tinyasr/app/ModelStore.java
grep -Fq 'ModelStore.installBundled(this)' "$packing/RustSpeechActivity.java"
grep -Fq 'RustSpeechBridge.pushAudio16' "$packing/RustSpeechAudio.java"
grep -Fq 'fn push_audio16<' "$bridge"
grep -Fq 'RustSpeechBridge.command(10,' "$packing/RustSpeechActivity.java"
grep -Fq 'WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON' "$packing/RustSpeechActivity.java"
grep -Fq 'IrisLiveSTTEguiNative.requestAnyRender' "$packing/RustSpeechActivity.java"
grep -Fq 'rust/target/android-jnilibs/arm64-v8a/libiris_live_stt_android.so' scripts/build-android-rust.sh
grep -Fq 'aarch64-linux-android23-clang.cmd' scripts/build-android-rust.ps1
grep -Fq 'libiris_live_stt_android.so' scripts/build-android-rust.ps1
if grep -Fq 'assembleCoreRustPreview' .github/workflows/build.yml; then
  echo 'Ordinary CI may not publish or substitute the experimental Rust renderer' >&2
  exit 1
fi
printf 'PASS: Rust Android preview sourceSet isolated; JNI, on-device model directory, permissions and mic lifecycle wired\n'
