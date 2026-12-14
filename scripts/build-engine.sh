#!/usr/bin/env bash
# Builds tinyasr (https://github.com/dkaraush/tinyasr, GPL-3.0-or-later) for
# Android arm64 and stages the static library, header and model packs.
#
# Needs: git, gzip, rustup, and the Android NDK (only for the final .so, which
# Gradle builds through CMake).
set -euo pipefail

REV="e034289132667fa8e87dd8d474a4dc59d447b2dc"

root="$(cd "$(dirname "$0")/.." && pwd)"
vendor="$root/third_party/tinyasr"
out="$root/app/src/main/cpp/prebuilt/arm64-v8a"

# The repository already contains the engine's sources and header. Never
# create a nested Git checkout over those files: checkout would fail on a
# fresh clone, or overwrite local source changes.
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
src="$work/engine"
git init -q "$src"
git -C "$src" remote add origin https://github.com/dkaraush/tinyasr.git
git -C "$src" fetch -q --depth 1 origin "$REV"
git -C "$src" checkout -q --detach FETCH_HEAD
test "$(git -C "$src" rev-parse HEAD)" = "$REV"

# Keep the upstream commit as the verified base, then apply the reviewable
# Iris Live streaming fix before compiling Android's static library. The
# installed vendor tree and actual build tree must remain byte-identical.
patch="$vendor/patches/0001-live-continuity.patch"
git -C "$src" apply --check "$patch"
git -C "$src" apply "$patch"
for part in Cargo.toml LICENSE include src; do
    diff -qr "$vendor/$part" "$src/$part"
done

rustup target add aarch64-linux-android
CARGO_TARGET_DIR="$work/target" cargo build --manifest-path "$src/Cargo.toml" --release --features c-api --target aarch64-linux-android

mkdir -p "$out"
cp "$work/target/aarch64-linux-android/release/libtinyasr.a" "$out/libtinyasr.a"

# Model packs (uncompressed .tzf + Silero VAD) for the "full" flavor.
assets="$root/app/src/full/assets/models"
mkdir -p "$assets"
gzip -dc "$src/models/en-fa.tzf.gz" > "$assets/en-fa.tzf"
gzip -dc "$src/models/en-ru-uk.tzf.gz" > "$assets/en-ru-uk.tzf"
gzip -dc "$src/models/silero_vad.onnx.gz" > "$assets/silero_vad.onnx"

echo "tinyasr $REV ready: $out/libtinyasr.a"
echo "models ready: $assets"
