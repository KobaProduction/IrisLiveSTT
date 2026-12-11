#!/usr/bin/env bash
# Sourced by publish-github.sh after preflight and local SHA-256 verification.
# Upload to an unpublished draft, verify exact remote assets, then promote.
stable_publish() {
  local repo=$1 tag=$2 commit=$3 full=$4 core=$5 windows=$6 manifest=$7
  [[ ${GITHUB_REF:-} == refs/heads/stable ]] || {
    echo 'Stable publication is restricted to the stable branch' >&2
    return 1
  }
  local current id state asset name size sha entry release
  current=$(gh api "repos/$repo/git/ref/heads/stable" --jq '.object.sha')
  [[ "$current" == "$commit" ]] || {
    echo 'Stable branch advanced; refusing release publication' >&2
    return 1
  }
  # Stable SemVer tags are immutable and may only move forward.
  local history previous version new_version
  history=$(gh api --paginate "repos/$repo/releases?per_page=100")
  new_version=${tag#v}
  local published_tags
  published_tags=$(jq -r '.[] | select(.draft == false and .prerelease == false) | .tag_name' <<< "$history") || return 1
  while IFS= read -r previous; do
    [[ "$previous" =~ ^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] || continue
    version=${previous#v}
    if [[ "$version" == "$new_version" ||
          "$(printf '%s\n%s\n' "$new_version" "$version" | sort -V | head -n 1)" == "$new_version" ]]; then
      echo "Stable version $tag is not newer than published $previous" >&2
      return 1
    fi
  done <<< "$published_tags"
  local tag_sha
  tag_sha=$(gh api "repos/$repo/git/ref/tags/$tag" --jq '.object.sha' 2>/dev/null || true)
  if [[ -n "$tag_sha" ]]; then
    [[ "$tag_sha" == "$commit" ]] || {
      echo 'Stable remote tag does not match built commit' >&2
      return 1
    }
  else
    gh api -X POST "repos/$repo/git/refs" -f "ref=refs/tags/$tag" -f "sha=$commit" >/dev/null
  fi
  # The releases/tags endpoint omits unpublished drafts (GitHub HTTP 404).
  # Search the authenticated releases list instead, including draft entries.
  state=$(gh api --paginate "repos/$repo/releases?per_page=100" |
    jq -sr --arg tag "$tag" '
      [.[][] | select(.tag_name == $tag)] |
      if length > 1 then error("Duplicate Stable releases")
      elif length == 1 then .[0]
      else empty end')
  if [[ -z "$state" ]]; then
    gh release create "$tag" --repo "$repo" --verify-tag --draft \
      --title "Iris Live STT ${tag#v} · Stable" \
      --notes 'Iris Live STT Stable: Windows x64 Setup and signed Android APKs.'
    state=$(gh api --paginate "repos/$repo/releases?per_page=100" |
      jq -sr --arg tag "$tag" '
        [.[][] | select(.tag_name == $tag)] |
        if length == 1 then .[0] else error("Stable draft not found") end')
  fi
  jq -e --arg tag "$tag" '.draft == true and .prerelease == false and .tag_name == $tag' \
    <<< "$state" >/dev/null || {
      echo 'Stable release already exists; refusing to mutate it' >&2
      return 1
    }
  id=$(jq -er '.id | select(type == "number")' <<< "$state")
  for asset in "$full" "$core" "$windows" "$manifest"; do
    name=$(basename "$asset")
    size=$(stat -c%s "$asset")
    sha="sha256:$(sha256sum "$asset" | cut -d' ' -f1)"
    entry=$(gh api "repos/$repo/releases/$id/assets?per_page=100" |
      jq -c --arg name "$name" '[.[] | select(.name == $name)]')
    case $(jq 'length' <<< "$entry") in
      0) gh release upload "$tag" "$asset" --repo "$repo" ;;
      1) ;;
      *) echo "Duplicate Stable asset: $name" >&2; return 1 ;;
    esac
    entry=$(gh api "repos/$repo/releases/$id/assets?per_page=100" |
      jq -c --arg name "$name" '[.[] | select(.name == $name)]')
    jq -e --arg sha "$sha" --argjson size "$size" \
      'length == 1 and .[0].state == "uploaded" and .[0].size == $size and .[0].digest == $sha' \
      <<< "$entry" >/dev/null || {
        echo "Stable asset failed remote SHA-256 verification: $name" >&2
        return 1
      }
  done
  release=$(gh api "repos/$repo/releases/$id")
  jq -e --arg tag "$tag" \
    '.draft == true and .tag_name == $tag and (.assets | length) == 4' \
    <<< "$release" >/dev/null || {
      echo 'Stable draft includes unknown assets or changed identity' >&2
      return 1
    }
  [[ $(gh api "repos/$repo/git/ref/heads/stable" --jq '.object.sha') == "$commit" ]] || {
    echo 'Stable branch changed while uploading; draft retained' >&2
    return 1
  }
  release=$(gh api -X PATCH "repos/$repo/releases/$id" -F draft=false \
    -F prerelease=false -f make_latest=true)
  jq -e --arg tag "$tag" \
    '.draft == false and .prerelease == false and .tag_name == $tag' \
    <<< "$release" >/dev/null
}
