#!/usr/bin/env bash
# One release-ref router shared by GitHub preflight and the offline gate.
# shellcheck disable=SC2034
# channel/branch/publish are intentionally exported as sourced-shell variables.
# Source this file, then call resolve_release_ref REF SHA. It only maps typed
# inputs; GitHub API confirms that the named ref still points at SHA.
resolve_release_ref() {
  local ref=${1:?Git ref required}
  local sha=${2:?source SHA required}
  local candidate
  [[ "$sha" =~ ^[a-f0-9]{40}$ ]] || {
    echo 'Invalid source commit SHA for release validation' >&2
    return 1
  }
  publish=false
  case "$ref" in
    refs/heads/main)
      channel=nightly
      branch=main
      publish=true
      ;;
    refs/heads/stable)
      channel=stable
      branch=stable
      publish=true
      ;;
    refs/heads/ci/main/*)
      channel=nightly
      branch=${ref#refs/heads/}
      candidate=${branch#ci/main/}
      [[ "$candidate" == "$sha" ]] || {
        echo 'Nightly CI candidate ref does not match the source SHA' >&2
        return 1
      }
      ;;
    refs/heads/ci/stable/*)
      channel=stable
      branch=${ref#refs/heads/}
      candidate=${branch#ci/stable/}
      [[ "$candidate" == "$sha" ]] || {
        echo 'Stable CI candidate ref does not match the source SHA' >&2
        return 1
      }
      ;;
    *)
      echo "Unsupported release or validation ref: $ref" >&2
      return 1
      ;;
  esac
}
