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
  # Only newer X.Y versions may become the latest non-prerelease.
  local history previous old_major old_minor new_major new_minor
  history=$(gh api --paginate "repos/$repo/releases?per_page=100")
  new_major=${tag#v}
  new_minor=${new_major#*.}
  new_major=${new_major%%.*}
  local published_tags
  published_tags=$(jq -r '.[] | select(.draft == false and .prerelease == false) | .tag_name' <<< "$history") || return 1
  while IFS= read -r previous; do
    [[ "$previous" =~ ^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] || continue
    old_major=${BASH_REMATCH[1]}
    old_minor=${BASH_REMATCH[2]}
    if (( old_major > new_major )) ||
       (( old_major == new_major && old_minor >= new_minor )); then
      echo "Stable version $tag is not newer than published $previous" >&2
      return 1
    fi
  done <<< "$published_tags"
  if gh api "repos/$repo/git/ref/tags/$tag" >/dev/null 2>&1; then
    [[ $(git rev-parse --verify "${tag}^{commit}") == "$commit" ]] || {
      echo 'Stable tag does not match the built commit' >&2
      return 1
    }
  else
    gh api -X POST "repos/$repo/git/refs" -f "ref=refs/tags/$tag" -f "sha=$commit" >/dev/null
  fi
  if gh api "repos/$repo/releases/tags/$tag" >/dev/null 2>&1; then
    state=$(gh api "repos/$repo/releases/tags/$tag")
    jq -e --arg tag "$tag" '.draft == true and .prerelease == false and .tag_name == $tag' \
      <<< "$state" >/dev/null || {
        echo 'Stable release already exists; refusing to mutate it' >&2
        return 1
      }
  else
    gh release create "$tag" --repo "$repo" --verify-tag --draft \
      --title "Iris Live STT ${tag#v} · Stable" \
      --notes 'Iris Live STT Stable: Windows x64 Setup and signed Android APKs.'
    state=$(gh api "repos/$repo/releases/tags/$tag")
  fi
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
