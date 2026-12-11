#!/usr/bin/env bash
# Offline fake GitHub provider: publishing one Nightly must leave exactly
# the latest Windows Setup, two Android APKs and release-manifest.json.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
repo=TEST
release_id=TEST
filenames=(
  IrisLiveSTT-nightly-0.1.2-android.apk
  IrisLiveSTT-nightly-0.1.2-android-core.apk
  IrisLiveSTT-nightly-0.1.2-windows-x64-setup.exe
)
jq -n --argjson count 10 '
  [range(1; $count+1) | {
    id: ., state:"uploaded", digest:"sha256:test", created_at:"2020-01-01T00:00:00Z",
    name: (if . == 7 then "IrisLiveSTT-nightly-0.1.2-android.apk"
       elif . == 8 then "IrisLiveSTT-nightly-0.1.2-android-core.apk"
       elif . == 9 then "IrisLiveSTT-nightly-0.1.2-windows-x64-setup.exe"
       elif . == 10 then "release-manifest.json"
       elif . == 5 then "release-manifest.previous.fake.json"
       elif . == 6 then "unrelated-stale-nightly.txt"
       else "IrisLiveSTT-nightly-0.1.1-obsolete.apk" end)
  }]' > "$work/assets.json"
gh() {
  if [[ "$1" == api && "$2" == --paginate ]]; then
    cat "$work/assets.json"
  elif [[ "$1" == api && "$2" == -X && "$3" == DELETE ]]; then
    local id=${4##*/}
    jq --argjson id "$id" 'map(select(.id != $id))' "$work/assets.json" > "$work/next.json"
    mv "$work/next.json" "$work/assets.json"
  else
    echo "Unexpected mocked GitHub request" >&2
    return 1
  fi
}
# shellcheck source=release/nightly-assets.sh
source release/nightly-assets.sh
nightly_cleanup_old_assets
actual=$(jq -r '.[].name' "$work/assets.json" | sort)
expected=$(printf '%s\n' "${filenames[@]}" release-manifest.json | sort)
[[ "$actual" == "$expected" ]]
echo 'Rolling Nightly retains exactly four assets; old builds and backups removed'
