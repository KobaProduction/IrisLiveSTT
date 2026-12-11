#!/usr/bin/env bash
# Host-only JNI contract test. Does not build an Android APK or use a device.
set -euo pipefail
cd "$(dirname "$0")/.."
command -v javac >/dev/null
command -v javap >/dev/null
command -v nm >/dev/null
command -v jq >/dev/null
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# A type-only stand-in lets Java verify the native class without Android SDK.
# Full Java surface/Activity compilation remains a separate Android gate.
cat > "$work/IrisLiveSTTEguiSurface.java" <<'JAVA'
package dev.tinyasr.app;
final class IrisLiveSTTEguiSurface {
    long handle() { return 1L; }
    void scheduleRender(long delayMillis) { }
}
JAVA
javac --release 17 -d "$work" \
  rust/src/platform/android/packaging/java/dev/tinyasr/app/RustSpeechBridge.java \
  rust/src/platform/android/packaging/java/dev/tinyasr/app/IrisLiveSTTEguiNative.java \
  "$work/IrisLiveSTTEguiSurface.java"
javap -s -p -classpath "$work" dev.tinyasr.app.IrisLiveSTTEguiNative \
  > "$work/methods.txt"
for method in create destroy surfaceReset render touch key text paste ime deleteSurrounding; do
  grep -Fq "native" "$work/methods.txt"
  grep -Fq " ${method}(" "$work/methods.txt"
done
cargo build --manifest-path rust/Cargo.toml --locked --offline \
  -p iris-live-stt-android --features bridge-check --message-format json \
  >"$work/cargo.json"
lib=$(jq -r 'select(.reason=="compiler-artifact" and .target.name=="iris_live_stt_android")
    | .filenames[] | select(endswith(".so"))' "$work/cargo.json" | tail -1)
if [[ -z "$lib" || ! -s "$lib" ]]; then
  echo 'JNI host shared-library artifact missing' >&2
  exit 1
fi
nm -D "$lib" | awk '{print $NF}' \
  | grep '^Java_dev_tinyasr_app_' > "$work/exports"
for symbol in open snapshot command pushAudio pushAudio16 close; do
  if ! grep -q "^Java_dev_tinyasr_app_RustSpeechBridge_${symbol}__" "$work/exports"; then
    echo "Missing JNI RustSpeechBridge symbol: $symbol" >&2
    exit 1
  fi
done
for symbol in create destroy surfaceReset render touch key text paste ime deleteSurrounding; do
  if ! grep -q "^Java_dev_tinyasr_app_IrisLiveSTTEguiNative_${symbol}__" "$work/exports"; then
    echo "Missing JNI IrisLiveSTTEguiNative symbol: $symbol" >&2
    exit 1
  fi
done
echo 'JNI bridge: 16 Java declarations and exported native methods match (host ABI only)'
