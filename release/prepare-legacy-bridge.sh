#!/usr/bin/env bash
# Offline staging for an explicitly authorized old-URL Android migration bridge.
# This NEVER signs, tags, uploads, publishes or accesses GitHub.
set -euo pipefail
cd "$(dirname "$0")/.."
tag="${1:?usage: prepare-legacy-bridge.sh <legacy-tag> <sequence> <signed-full.apk> <signed-core.apk> <output-dir>}"
sequence="${2:?global first-parent sequence required}"
full="${3:?signed full APK required}"
core="${4:?signed core APK required}"
output="${5:?new output directory required}"
if [[ ! "$tag" =~ ^koba-v2\.2-voice-preview\.([1-9][0-9]+)$ ]] ||
   (( 10#${BASH_REMATCH[1]:-0} < 10 )); then
  echo 'The bridge needs a NEW legacy Preview tag numbered 10 or later' >&2
  exit 1
fi
if [[ ! "$sequence" =~ ^[1-9][0-9]{0,8}$ ]] || (( sequence > 1000000000 )); then
  echo 'Invalid first-parent sequence' >&2
  exit 1
fi
code=$((1000 + 2 * sequence + 1))
if (( code > 2100000000 || code <= 33 )); then
  echo 'Bridge Android versionCode cannot safely upgrade Preview 9' >&2
  exit 1
fi
if [[ -e "$output" ]]; then
  echo 'Refusing to overwrite an existing legacy bridge directory' >&2
  exit 1
fi
apksigner="${APKSIGNER:-apksigner}"
analyst="${APKANALYZER:-apkanalyzer}"
for tool in "$apksigner" "$analyst"; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "Required Android SDK verification tool unavailable: $tool" >&2
    exit 1
  fi
done
expected_signer="$(sed -n "s/^expected_signer='\([0-9a-f]*\)'$/\1/p" release/sign-android-apks.sh)"
if [[ ! "$expected_signer" =~ ^[a-f0-9]{64}$ ]]; then
  echo 'Original APK signing identity is not pinned correctly' >&2
  exit 1
fi
for entry in "$full:dev.tinyasr.app" "$core:dev.tinyasr.app.core"; do
  file="${entry%:*}"
  package="${entry##*:}"
  if [[ ! -s "$file" || ! -f "$file" || -L "$file" ]]; then
    echo 'Original signed APK is absent, empty, not a regular file, or is a symlink' >&2
    exit 1
  fi
  verify="$("$apksigner" verify --print-certs "$file")"
  signer="$(sed -n 's/^Signer #[0-9][0-9]* certificate SHA-256 digest: //p' <<< "$verify")"
  actual_package="$("$analyst" manifest application-id "$file")"
  actual_code="$("$analyst" manifest version-code "$file")"
  actual_version="$("$analyst" manifest version-name "$file")"
  if [[ "$signer" != "$expected_signer" || "$actual_package" != "$package" ||
        "$actual_code" != "$code" || "$actual_version" != '2.2' ]]; then
    echo "Bridge APK does not match pinned signature, package, versionCode or versionName: $package" >&2
    exit 1
  fi
done
mkdir -p "$(dirname "$output")"
work="$(mktemp -d "$(dirname "$output")/.iris-live-stt-bridge.XXXXXXXX")"
trap 'rm -rf "$work"' EXIT
cp -- "$full" "$work/tinyasr-full-debug.apk"
cp -- "$core" "$work/tinyasr-core-debug.apk"
(cd "$work" && sha256sum -- tinyasr-full-debug.apk tinyasr-core-debug.apk > checksums.txt && sha256sum -c checksums.txt)
mv -- "$work" "$output"
trap - EXIT
printf 'Legacy bridge staged locally: %s (%s, versionCode %s)\n' "$output" "$tag" "$code"
echo 'NOT signed, published or uploaded. Publish only BEFORE repository rename after real APK and Preview 9 device acceptance.'
