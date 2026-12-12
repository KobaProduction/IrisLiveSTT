#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
manifest=rust/Cargo.toml
# cargo fmt --all would also visit the pinned vendored GPL tinyasr path
# dependency. Format only first-party Iris Live packages, never vendor code.
first_party=(
  iris-live-stt-domain
  iris-live-stt-application
  iris-live-stt-infrastructure
  iris-live-stt-client-core
  iris-live-stt-presentation
  iris-live-stt-client-ui
  iris-live-stt-windows
  iris-live-stt-linux
  iris-live-stt-android
  iris-live-stt-quality
  iris-live-stt-release
  iris-live-stt-windows-installer
)
for package in "${first_party[@]}"; do
  cargo fmt --manifest-path "$manifest" --package "$package" -- --check
done
cargo clippy --manifest-path "$manifest" --workspace --all-targets --locked --offline -- \
  -D warnings -W clippy::pedantic -W clippy::nursery
# Check JNI exports even when building tests on a non-Android host.
cargo clippy --manifest-path "$manifest" -p iris-live-stt-android \
  --features bridge-check --all-targets --locked --offline -- \
  -D warnings -W clippy::pedantic -W clippy::nursery
cargo test --manifest-path "$manifest" --workspace --locked --offline
cargo run --manifest-path "$manifest" --locked --offline --quiet \
  -p iris-live-stt-quality

# Check the host JNI export table without pretending to build an Android APK.
bash scripts/check-rust-jni-abi.sh
