#!/usr/bin/env bash
# Offline packaging of two APKs. Authorized publication signs/validates first.
# Neither this script nor the Rust manifest writer contacts GitHub.
set -euo pipefail
cd "$(dirname "$0")/.."
channel=${1:?channel}
version=${2:?base version}
sequence=${3:?global first-parent sequence}
revision=${4:?nightly revision (zero stable)}
commit=${5:?source git SHA}
dir=${6:?artifact directory}
windows=${7:-}
full="$dir/iris-live-stt-full-debug.apk"
core="$dir/iris-live-stt-core-debug.apk"
test -s "$full" && test -s "$core"
manifest="$dir/release-manifest.json"
if [[ -n "$windows" ]]; then
  test -s "$windows"
  test -s "$dir/windows-update-manifest.json"
  cargo run --quiet --locked --offline --manifest-path rust/Cargo.toml \
    -p iris-live-stt-windows-installer -- verify-feed "$dir" "$windows"
  jq -e --arg channel "$channel" --arg version "$version" \
    --arg commit "$commit" --argjson sequence "$sequence" --argjson revision "$revision" \
    --arg name "$(basename "$windows")" '
    .schema == 1 and .product == "KobaProduction.IrisLive.Windows"
    and .channel == $channel and .version == $version
    and .sequence == $sequence and .revision == $revision and .commit == $commit
    and .installer.name == $name
  ' "$dir/windows-update-manifest.json" >/dev/null
fi
if [ -e "$manifest" ]; then
  echo 'Refusing to overwrite an existing release manifest' >&2
  exit 1
fi
cargo run --quiet --locked --offline --manifest-path rust/Cargo.toml \
  -p iris-live-stt-release -- manifest "$channel" "$version" "$sequence" \
  "$revision" "$commit" "$full" "$core" "$manifest" ${windows:+"$windows"}

# Validate both source APKs before renaming either one. jq is a JSON filter,
# not a second application implementation language or a Python dependency.
files=("$full" "$core")
keys=(android android-core)
new_names=()
for index in 0 1; do
  key=${keys[$index]}
  source=${files[$index]}
  name=$(jq -er --arg key "$key" '.packages[$key].name' "$manifest")
  if [[ ! "$name" =~ ^IrisLive-[a-zA-Z0-9._-]+\.apk$ ]]; then
    echo 'Unsafe release asset name' >&2; exit 1
  fi
  dest="$dir/$name"
  if [ -e "$dest" ]; then echo "Release asset already exists: $name" >&2; exit 1; fi
  expected_size=$(jq -er --arg key "$key" '.packages[$key].size' "$manifest")
  expected_sha=$(jq -er --arg key "$key" '.packages[$key].sha256' "$manifest")
  if [[ $(stat -c%s "$source") != "$expected_size" ]] ||
     [[ $(sha256sum "$source" | cut -d' ' -f1) != "$expected_sha" ]]; then
    echo "Release asset differs from the verified manifest: $name" >&2
    exit 1
  fi
  new_names+=("$dest")
done
mv -- "${files[0]}" "${new_names[0]}"
mv -- "${files[1]}" "${new_names[1]}"
echo 'Release assets and manifest staged locally (not uploaded).'
if [[ -n "$windows" ]]; then
  (cd "$dir" && sha256sum -- *.apk "$(basename "$windows")" release-manifest.json > checksums.txt)
else
  (cd "$dir" && sha256sum -- *.apk release-manifest.json > checksums.txt)
fi
