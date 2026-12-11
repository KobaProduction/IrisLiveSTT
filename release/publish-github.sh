#!/usr/bin/env bash
# Publisher for policy-authorized main Nightly or stable branch Stable workflows.
# Stable is immutable. Nightly stages each asset before replacing its manifest.
set -euo pipefail
repo=KobaProduction/IrisLiveSTT
channel=${1:?stable or nightly}
tag=${2:?tag}
commit=${3:?40-hex source commit}
dist=${4:?release asset directory}
if [[ ${GITHUB_REPOSITORY:-} != "$repo" ]]; then
  echo 'GitHub publishing requires the matching repository workflow' >&2
  exit 1
fi
if [[ ! "$commit" =~ ^[a-f0-9]{40}$ ]] || [[ "$channel" != stable && "$channel" != nightly ]]; then
  echo 'Invalid release identity' >&2
  exit 1
fi
if [[ "$channel" = stable && ! "$tag" =~ ^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] ||
   [[ "$channel" = nightly && "$tag" != nightly ]]; then
  echo 'Unexpected release tag for channel' >&2
  exit 1
fi
if [[ $(git rev-parse --verify HEAD) != "$commit" ]]; then
  echo 'Publish HEAD differs from built commit' >&2; exit 1
fi
if ! command -v gh >/dev/null || [[ -z ${GH_TOKEN:-} ]]; then
  echo 'Authorized gh and GH_TOKEN are required' >&2; exit 1
fi
manifest="$dist/release-manifest.json"
test -s "$manifest"
# Read the exact signed release manifest with jq; no Python or second runtime.
if ! jq -e --arg channel "$channel" --arg commit "$commit" '
  .schema == 3 and .channel == $channel and .commit == $commit
  and (.packages | (keys | sort) == (["android", "android-core", "windows-x86_64"] | sort))
' "$manifest" >/dev/null; then
  echo 'Release manifest identity mismatch' >&2; exit 1
fi
mapfile -t filenames < <(jq -r '.packages.android.name, .packages["android-core"].name, .packages["windows-x86_64"].name' "$manifest")
if [[ ${#filenames[@]} != 3 ]]; then echo 'Missing expected release assets' >&2; exit 1; fi
full="$dist/${filenames[0]}"
core="$dist/${filenames[1]}"
windows="$dist/${filenames[2]}"
test -s "$full" && test -s "$core" && test -s "$windows"
# Validate the actual signed bytes against the chosen manifest before
# creating or modifying a GitHub Release.
for index in 0 1 2; do
  case $index in
    0) key=android;;
    1) key=android-core;;
    2) key='windows-x86_64';;
  esac
  name=${filenames[$index]}
  if [[ ! "$name" =~ ^IrisLiveSTT-[a-zA-Z0-9._-]+\.(apk|exe)$ ]]; then
    echo 'Unsafe release asset filename' >&2; exit 1
  fi
  actual_size=$(stat -c%s "$dist/$name")
  actual_sha=$(sha256sum "$dist/$name" | cut -d' ' -f1)
  if ! jq -e --arg key "$key" --arg name "$name" \
      --arg sha "$actual_sha" --argjson size "$actual_size" '
      .packages[$key].name == $name and .packages[$key].size == $size
      and .packages[$key].sha256 == $sha
    ' "$manifest" >/dev/null; then
    echo 'Published APK differs from the release manifest' >&2; exit 1
  fi
done
if [[ "$channel" = stable ]]; then
  source "$(dirname "$0")/publish-stable.sh"
  stable_publish "$repo" "$tag" "$commit" "$full" "$core" "$windows" "$manifest"
  exit 0
fi

if [[ ${GITHUB_REF:-} != refs/heads/main ]]; then
  echo 'Nightly publication is restricted to the main branch' >&2; exit 1
fi
# Nightly is one rolling GitHub release; old signed APKs are retained so
# clients that already fetched an earlier manifest can still finish download.
remote_head=$(gh api "repos/$repo/git/ref/heads/main" --jq '.object.sha')
if [[ "$remote_head" != "$commit" ]]; then
  echo 'Nightly requires the current main HEAD; another commit superseded it' >&2
  exit 1
fi
if ! gh release view nightly --repo "$repo" >/dev/null 2>&1; then
  gh release create nightly --repo "$repo" --target "$commit" --prerelease \
    --latest=false --title 'Iris Live STT Nightly' \
    --notes 'Nightly assets are being staged. Wait for the verified manifest.'
fi
release_id=$(gh api "repos/$repo/releases/tags/nightly" --jq '.id')
if [[ ! "$release_id" =~ ^[0-9]+$ ]]; then echo 'Invalid Nightly release ID' >&2; exit 1; fi
asset_info() {
  gh api --paginate "repos/$repo/releases/$release_id/assets?per_page=100" |
    jq -sr --arg name "$1" '
      [.[][] | select(.name == $name)] |
      if length > 1 then error("Duplicate GitHub asset")
      elif length == 1 then .[0] | [.id, .size, .digest, .state] | map(tostring) | join("|")
      else "" end
    '
}
verify_uploaded() {
  local name=$1 file=$2 info size digest state expected
  info=$(asset_info "$name")
  [[ -n "$info" ]] || { echo "No uploaded asset: $name" >&2; exit 1; }
  IFS='|' read -r _ size digest state <<< "$info"
  expected="sha256:$(sha256sum "$file" | cut -d' ' -f1)"
  if [[ "$state" != uploaded || "$size" != "$(stat -c%s "$file")" || "$digest" != "$expected" ]]; then
    echo "Uploaded asset content differs: $name" >&2; exit 1
  fi
}
upload_if_absent() {
  local file=$1 name info
  name=$(basename "$file")
  info=$(asset_info "$name")
  if [[ -z "$info" ]]; then gh release upload nightly "$file" --repo "$repo"; fi
  verify_uploaded "$name" "$file"
}
source "$(dirname "$0")/nightly-assets.sh"
nightly_restore_missing_manifest
active=$(asset_info release-manifest.json)
previous_sequence=0
previous_commit=''
previous_version=''
previous_manifest_digest=''
previous_names=()
if [[ -n "$active" ]]; then
  nightly_read_active "$active" "$dist"
  if (( previous_sequence > $(jq -er '.sequence' "$manifest") )); then
    echo 'Nightly candidate is older than the published release; skipping'
    exit 0
  fi
  new_version=$(jq -er '.version' "$manifest")
  if [[ "$previous_version" != "$new_version" ]]; then
    if [[ "$previous_version" == 2.2 && "$new_version" == 1.1.1 ]]; then
      # Explicit operator-requested first SemVer baseline reset. Android
      # versionCode and global sequence still increase monotonically.
      echo 'Migrating Nightly from legacy 2.2 to 1.1.1'
    elif [[ "$(printf '%s\n%s\n' "$new_version" "$previous_version" | sort -V | head -n 1)" == "$new_version" ]]; then
      echo 'Nightly version would be downgraded' >&2
      exit 1
    fi
  fi
  if (( previous_sequence == $(jq -er '.sequence' "$manifest") )); then
    current_digest="sha256:$(sha256sum "$manifest" | cut -d' ' -f1)"
    if [[ "$previous_commit" != "$commit" || "$previous_manifest_digest" != "$current_digest" ]]; then
      echo 'Nightly at the same sequence has conflicting release bytes' >&2
      exit 1
    fi
    for existing in "$full" "$core" "$windows"; do
      verify_uploaded "$(basename "$existing")" "$existing"
    done
    echo 'The same verified Nightly was already published'
    exit 0
  fi
fi
upload_if_absent "$full"
upload_if_absent "$core"
upload_if_absent "$windows"
# Stage a versioned manifest before any public release identity changes.
pending="release-manifest.${commit}.pending.json"
cp "$manifest" "$dist/$pending"
trap 'rm -f "$dist/$pending"' EXIT
upload_if_absent "$dist/$pending"

# Verify latest remote main once more before switching the public manifest.
if [[ $(gh api "repos/$repo/git/ref/heads/main" --jq '.object.sha') != "$commit" ]]; then
  echo 'Main advanced during Nightly staging; active manifest unchanged' >&2; exit 1
fi
old_id=''
old_name=''
if [[ -n "$active" ]]; then
  IFS='|' read -r old_id _ old_digest _ <<< "$active"
  old_name="release-manifest.previous.${old_digest#sha256:}.json"
  if [[ -n $(asset_info "$old_name") ]]; then
    echo 'Previous manifest backup already exists; refusing ambiguous promotion' >&2
    exit 1
  fi
  gh api -X PATCH "repos/$repo/releases/assets/$old_id" -f "name=$old_name" >/dev/null
fi
pending_info=$(asset_info "$pending")
IFS='|' read -r pending_id _ _ _ <<< "$pending_info"
if ! gh api -X PATCH "repos/$repo/releases/assets/$pending_id" \
  -f 'name=release-manifest.json' >/dev/null; then
  if [[ -n "$old_id" ]]; then
    gh api -X PATCH "repos/$repo/releases/assets/$old_id" \
      -f 'name=release-manifest.json' >/dev/null || true
  fi
  echo 'Nightly manifest promotion failed' >&2
  exit 1
fi
verify_uploaded release-manifest.json "$manifest"
# Only now can the rolling tag point at the confirmed source commit.
gh api -X PATCH "repos/$repo/git/refs/tags/nightly" -f "sha=$commit" -F force=true >/dev/null
nightly_version=${filenames[0]#IrisLiveSTT-nightly-}
nightly_version=${nightly_version%-android.apk}
gh release edit nightly --repo "$repo" --latest=false --prerelease \
  --title "Iris Live STT Nightly $nightly_version" \
  --notes "Iris Live STT Nightly: Windows x64 Setup, two signed Android APKs and verified release-manifest.json."
# Drop stale Nightly assets only after the current manifest and tag
# are both verified and publicly promoted. Preserve one prior complete set.
nightly_cleanup_old_assets "$old_name" "${previous_names[@]}"
