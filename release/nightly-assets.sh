#!/usr/bin/env bash
# shellcheck disable=SC2034,SC2154
# This helper is sourced into the publisher and shares its validated context:
# repo, release_id, filenames, and prior-manifest outputs.
# Sourced by publish-github.sh. Operates only on Iris-owned assets of the
# one mutable "nightly" release, never historical Preview/Stable releases.

nightly_owned_asset() {
  local name=$1
  [[ "$name" =~ ^IrisLiveSTT-nightly-[0-9]+\.[0-9]+\.[0-9]+-(android(-core)?\.apk|windows-x64-setup\.exe)$ ]] ||
    [[ "$name" =~ ^release-manifest\.(previous\.[a-f0-9]{64}|[a-f0-9]{40}\.pending)\.json$ ]]
}

nightly_asset_rows() {
  gh api --paginate "repos/$repo/releases/$release_id/assets?per_page=100" |
    jq -sr '.[][] | [.id,.name,.digest,.state,(.created_at // "")] | @tsv'
}

nightly_restore_missing_manifest() {
  [[ -z $(asset_info release-manifest.json) ]] || return 0
  local candidates=()
  local id name sha state _created
  while IFS=$'\t' read -r id name sha state _created; do
    [[ "$name" =~ ^release-manifest\.previous\.[a-f0-9]{64}\.json$ ]] || continue
    candidates+=("$id|$name|$sha|$state")
  done < <(nightly_asset_rows)
  if [[ ${#candidates[@]} -eq 0 ]]; then
    return 0
  fi
  # The most recently uploaded backup has the largest provider asset ID.
  # Each candidate must identify its SHA-256, or recovery stops.
  local latest=0 candidate candidate_id selected=''
  for candidate in "${candidates[@]}"; do
    candidate_id=${candidate%%|*}
    if [[ ! "$candidate_id" =~ ^[0-9]+$ ]]; then
      echo 'Invalid Nightly backup asset ID' >&2
      return 1
    fi
    if (( candidate_id > latest )); then
      latest=$candidate_id
      selected=$candidate
    fi
  done
  IFS='|' read -r id name sha state <<< "$selected"
  local checksum=${name#release-manifest.previous.}
  checksum=${checksum%.json}
  if [[ "$state" != uploaded || "$sha" != "sha256:$checksum" ]]; then
    echo 'Nightly recovery manifest digest differs from its owned filename' >&2
    return 1
  fi
  gh api -X PATCH "repos/$repo/releases/assets/$id" -f 'name=release-manifest.json' >/dev/null
}

nightly_read_active() {
  local entry=$1 root=$2
  local id size sha state folder document
  IFS='|' read -r id size sha state <<< "$entry"
  if [[ "$state" != uploaded || ! "$size" =~ ^[0-9]+$ || ! "$sha" =~ ^sha256:[a-f0-9]{64}$ ]]; then
    echo 'Nightly active manifest has no trusted digest' >&2
    return 1
  fi
  folder=$(mktemp -d "$root/.iris-active-nightly.XXXXXXXX")
  if ! gh release download nightly --repo "$repo" --pattern 'release-manifest.json' --dir "$folder"; then
    rmdir "$folder" 2>/dev/null || true
    echo 'Could not retrieve the previous active Nightly manifest' >&2
    return 1
  fi
  document="$folder/release-manifest.json"
  if [[ $(stat -c%s "$document") != "$size" ||
        "sha256:$(sha256sum "$document" | cut -d' ' -f1)" != "$sha" ]]; then
    echo 'Previous Nightly manifest failed SHA-256 verification' >&2
    return 1
  fi
  jq -e '.schema == 3 and .channel == "nightly" and
    (.packages | (keys | sort) == (["android","android-core","windows-x86_64"] | sort))' \
    "$document" >/dev/null || return 1
  previous_manifest_digest=$sha
  previous_version=$(jq -er '.version | select(type=="string" and test("^(0|[1-9][0-9]*)[.](0|[1-9][0-9]*)([.](0|[1-9][0-9]*))?$"))' "$document")
  previous_sequence=$(jq -er '.sequence | select(type=="number" and . > 0)' "$document")
  previous_commit=$(jq -er '.commit | select(type=="string" and test("^[a-f0-9]{40}$"))' "$document")
  mapfile -t previous_names < <(jq -er '
    .packages.android.name, .packages["android-core"].name,
    .packages["windows-x86_64"].name | select(type == "string")' "$document")
  if [[ ${#previous_names[@]} -ne 3 ]]; then
    echo 'Prior Nightly package list is incomplete' >&2
    return 1
  fi
  local index
  for index in 0 1 2; do
    nightly_owned_asset "${previous_names[$index]}" || {
      echo 'Prior Nightly manifest references an unmanaged asset' >&2
      return 1
    }
    if [[ -z $(asset_info "${previous_names[$index]}") ]]; then
      echo 'Prior Nightly package has disappeared from the release' >&2
      return 1
    fi
  done
  rm -f "$document"
  rmdir "$folder"
}

# Exactly one published Nightly bundle: Windows Setup, two APKs, manifest.
# Historical packages and staging backups never survive promotion.
nightly_cleanup_old_assets() {
  local keep=("release-manifest.json" "${filenames[@]}")
  local id name _digest _state _created item retained
  while IFS=$'\t' read -r id name _digest _state _created; do
    retained=false
    for item in "${keep[@]}"; do
      if [[ "$name" == "$item" ]]; then retained=true; break; fi
    done
    [[ "$retained" == true ]] && continue
    [[ "$id" =~ ^[0-9]+$ ]] || return 1
    gh api -X DELETE "repos/$repo/releases/assets/$id" >/dev/null
  done < <(nightly_asset_rows)
  local actual expected
  actual=$(nightly_asset_rows | cut -f2 | sort)
  expected=$(printf '%s\n' "${keep[@]}" | sort)
  if [[ "$actual" != "$expected" ]]; then
    echo 'Rolling Nightly still contains unexpected assets' >&2
    return 1
  fi
}
