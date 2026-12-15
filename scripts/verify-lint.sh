#!/usr/bin/env bash
# Fast, shared first-party Rust lint gate. No unit tests, model downloads,
# Android APK packaging, Windows installer or GitHub operations.
set -euo pipefail
cd "$(dirname "$0")/.."
manifest=rust/Cargo.toml

# cargo fmt --all would also visit the vendored GPL tinyasr dependency.
# Format only first-party Iris Live packages.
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
# Explicitly lint the host-checkable Android JNI feature as well.
cargo clippy --manifest-path "$manifest" -p iris-live-stt-android \
  --features bridge-check --all-targets --locked --offline -- \
  -D warnings -W clippy::pedantic -W clippy::nursery

# The project-specific AST/architecture analyzer is a lint gate, not a test suite.
cargo run --manifest-path "$manifest" --locked --offline --quiet \
  -p iris-live-stt-quality
