#!/usr/bin/env bash
# Build the *future* shared Rust Android library without touching the current APK.
# Android entrypoints and native renderer still require separate device acceptance.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME to an installed Android NDK}"
: "${ANDROID_HOME:?Set ANDROID_HOME to an installed Android SDK}"
abi=aarch64-linux-android
api=23
if [[ "$OSTYPE" == linux* ]]; then
  host=linux-x86_64
  compiler="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/$host/bin/aarch64-linux-android${api}-clang"
else
  echo 'Run Android Rust packaging from the configured Linux Android CI toolchain.' >&2
  exit 1
fi
test -x "$compiler" || { echo 'Missing aarch64 NDK linker' >&2; exit 1; }
rustup target list --installed | grep -Fxq "$abi" || {
  echo 'Rust Android std target is missing. Install it first with rustup.' >&2
  exit 1
}
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$compiler"
export CARGO_TARGET_DIR="$PWD/rust/target"
cargo fetch --manifest-path rust/Cargo.toml --locked --target "$abi"
cargo build --manifest-path rust/Cargo.toml --locked --offline --release \
  -p iris-live-stt-android --target "$abi"
test -s "rust/target/$abi/release/libiris_live_stt_android.so"
# Staged only under ignored rust/target: never check in binary blobs and
# never alter existing Java/JNI release or default debug variants.
install -D -m 0644 "rust/target/$abi/release/libiris_live_stt_android.so" \
  "rust/target/android-jnilibs/arm64-v8a/libiris_live_stt_android.so"
echo "Staged Rust Android library (not installed): rust/target/android-jnilibs/arm64-v8a/libiris_live_stt_android.so"
echo 'To make a separate test APK: gradle assembleCoreRustPreview --no-daemon'
