#!/usr/bin/env bash
# Explicit opt-in local tinyasr fixtures for Linux decoder acceptance.
# No installation, user-model mutation, signing or release publication.
set -euo pipefail
cd "$(dirname "$0")/.."
for dependency in jq curl gzip sha256sum; do
  command -v "$dependency" >/dev/null || { echo "Missing $dependency" >&2; exit 2; }
done
root=rust/target/linux-test-models
if [[ -L $root ]]; then echo 'Refusing symlink model fixture destination' >&2; exit 2; fi
mkdir -p "$root"
revision=$(jq -er '.source_revision' scripts/pinned-models.json)
for name in en-ru-uk.tzf silero_vad.onnx; do
  meta=$(jq -ec --arg name "$name" '.models[]|select(.name==$name)' scripts/pinned-models.json)
  archive_name=$(jq -r '.compressed' <<< "$meta")
  expected_sha=$(jq -r '.sha256' <<< "$meta")
  expected_size=$(jq -r '.size' <<< "$meta")
  destination="$root/$name"
  if [[ -L $destination ]]; then echo "Unsafe link: $destination" >&2; exit 1; fi
  if [[ ! -e $destination ]]; then
    archive=$(mktemp "$root/.download-XXXXXX.gz")
    unpacked=$(mktemp "$root/.unpacked-XXXXXX.part")
    trap 'rm -f -- "${archive:-}" "${unpacked:-}"' EXIT
    curl --fail --location --silent --show-error --retry 2 --max-time 180 \
      "https://raw.githubusercontent.com/dkaraush/tinyasr/$revision/models/$archive_name" -o "$archive"
    gzip -t "$archive"
    gzip -dc "$archive" > "$unpacked"
    test "$(wc -c < "$unpacked")" -eq "$expected_size" || { echo "Bad size: $name" >&2; exit 1; }
    test "$(sha256sum "$unpacked" | cut -d' ' -f1)" = "$expected_sha" || { echo "Bad digest: $name" >&2; exit 1; }
    mv -n -- "$unpacked" "$destination"
    rm -f -- "$archive"
    trap - EXIT
  fi
  test "$(wc -c < "$destination")" -eq "$expected_size" || { echo "Bad installed size: $name" >&2; exit 1; }
  test "$(sha256sum "$destination" | cut -d' ' -f1)" = "$expected_sha" || { echo "Bad installed digest: $name" >&2; exit 1; }
  echo "VERIFIED $destination"
done
