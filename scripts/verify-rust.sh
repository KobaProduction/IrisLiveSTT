#!/usr/bin/env bash
# Full Rust verification shared by pre-push and GitHub CI.
set -euo pipefail
cd "$(dirname "$0")/.."

bash scripts/verify-lint.sh

manifest=rust/Cargo.toml
cargo test --manifest-path "$manifest" --workspace --locked --offline

# Verify host JNI exports against Java declarations and exercise JNI smoke tests.
# This is not a native Android APK build.
bash scripts/check-rust-jni-abi.sh
