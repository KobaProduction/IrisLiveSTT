#!/usr/bin/env bash
# Offline fake provider contract for the Nightly release's bounded asset set.
# Never sends GitHub requests; all writes are to an isolated temporary fixture.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
sha=$(printf 'a%.0s' {1..64})
old='2020-01-01T00:00:00Z'
recent=$(date -u +'%Y-%m-%dT%H:%M:%SZ')
cat > "$work/assets.json" <<JSON
[
  {"id":101,"name":"IrisLiveSTT-nightly-1.1.1.1-android.apk","digest":"sha256:$sha","state":"uploaded","created_at":"$old"},
  {"id":102,"name":"IrisLiveSTT-nightly-1.1.1.1-android-core.apk","digest":"sha256:$sha","state":"uploaded","created_at":"$old"},
  {"id":103,"name":"IrisLiveSTT-nightly-1.1.1.1-windows-x64-setup.exe","digest":"sha256:$sha","state":"uploaded","created_at":"$old"},
  {"id":104,"name":"IrisLiveSTT-nightly-1.1.1.2-android.apk","digest":"sha256:$sha","state":"uploaded"},
  {"id":105,"name":"IrisLiveSTT-nightly-1.1.1.2-android-core.apk","digest":"sha256:$sha","state":"uploaded"},
  {"id":106,"name":"IrisLiveSTT-nightly-1.1.1.2-windows-x64-setup.exe","digest":"sha256:$sha","state":"uploaded"},
  {"id":107,"name":"IrisLiveSTT-nightly-1.1.1.3-android.apk","digest":"sha256:$sha","state":"uploaded"},
  {"id":108,"name":"IrisLiveSTT-nightly-1.1.1.3-android-core.apk","digest":"sha256:$sha","state":"uploaded"},
  {"id":109,"name":"IrisLiveSTT-nightly-1.1.1.3-windows-x64-setup.exe","digest":"sha256:$sha","state":"uploaded"},
  {"id":110,"name":"release-manifest.previous.$sha.json","digest":"sha256:$sha","state":"uploaded"},
  {"id":111,"name":"release-manifest.json","digest":"sha256:$sha","state":"uploaded"},
  {"id":112,"name":"readme-unrelated.txt","digest":"sha256:$sha","state":"uploaded"},
  {"id":113,"name":"IrisLiveSTT-nightly-1.1.1.0-android.apk","digest":"sha256:$sha","state":"uploaded","created_at":"$recent"}
]
JSON
repo=TEST
release_id=TEST
filenames=(
  IrisLiveSTT-nightly-1.1.1.3-android.apk
  IrisLiveSTT-nightly-1.1.1.3-android-core.apk
  IrisLiveSTT-nightly-1.1.1.3-windows-x64-setup.exe
)
gh() {
  case "$1 $2 $3" in
    "api --paginate "*)
      # Two JSON pages as returned by the real gh api --paginate.
      jq '.[0:7]' "$work/assets.json"
      jq '.[7:]' "$work/assets.json"
      ;;
    "api -X DELETE")
      printf '%s\n' "$4" >> "$work/deleted"
      ;;
    "api -X PATCH")
      printf '%s %s\n' "$4" "$5" >> "$work/restored"
      ;;
    "release download nightly")
      cp "$work/previous.json" "${9}/release-manifest.json"
      ;;
    *) echo "Unexpected mock gh operation: $*" >&2; return 1 ;;
  esac
}
source release/nightly-assets.sh
nightly_cleanup_old_assets "release-manifest.previous.$sha.json" \
  IrisLiveSTT-nightly-1.1.1.2-android.apk \
  IrisLiveSTT-nightly-1.1.1.2-android-core.apk \
  IrisLiveSTT-nightly-1.1.1.2-windows-x64-setup.exe
test "$(wc -l < "$work/deleted")" -eq 3
for id in 101 102 103; do
  grep -Fxq "repos/TEST/releases/assets/$id" "$work/deleted"
done
test "$(jq -s 'length' "$work/assets.json")" -eq 1
# A release asset not owned by Iris must not be deleted.
! grep -Fq 'assets/112' "$work/deleted"
! grep -Fq 'assets/113' "$work/deleted"
# Missing active manifest recovery restores the latest digested backup,
# not a random historical prerelease or user-managed release file.
asset_info() { :; }
nightly_restore_missing_manifest
grep -Fxq 'repos/TEST/releases/assets/110 -f' "$work/restored" || {
  echo 'No backed-up manifest was restored' >&2
  exit 1
}
# The active-manifest reader validates a downloaded previous manifest
# and reads one exact previous asset set before a new rolling publication.
cat > "$work/previous.json" <<JSON
{
  "schema":3,"channel":"nightly","version":"1.1.1","sequence":44,
  "commit":"$(printf 'a%.0s' {1..40})",
  "packages":{
    "android":{"name":"IrisLiveSTT-nightly-1.1.1.2-android.apk"},
    "android-core":{"name":"IrisLiveSTT-nightly-1.1.1.2-android-core.apk"},
    "windows-x86_64":{"name":"IrisLiveSTT-nightly-1.1.1.2-windows-x64-setup.exe"}
  }
}
JSON
asset_info() { printf '101|5|sha256:%s|uploaded\n' "$sha"; }
previous_size=$(stat -c%s "$work/previous.json")
previous_sha=$(sha256sum "$work/previous.json" | cut -d' ' -f1)
nightly_read_active "220|$previous_size|sha256:$previous_sha|uploaded" "$work"
test "$previous_sequence" -eq 44
test "$previous_version" = 1.1.1
test "$previous_commit" = "$(printf 'a%.0s' {1..40})"
test "${#previous_names[@]}" -eq 3
printf 'Nightly cleanup fixture: only three oldest owned assets were removed\n'
