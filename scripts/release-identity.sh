#!/usr/bin/env bash
# Read-only Git release identity resolver; output KEY=value shell lines.
# Call only on a committed, clean release candidate, NEVER from a dirty tree.
set -euo pipefail
cd "$(dirname "$0")/.."
channel=${1:?expected stable or nightly}
case "$channel" in stable|nightly);; *) echo 'channel must be stable or nightly' >&2; exit 2;; esac
if [[ -n $(git status --porcelain --untracked-files=normal) ]]; then
  echo 'Release identity requires a clean checkout' >&2
  exit 1
fi
commit=$(git rev-parse --verify HEAD)
if [[ ! "$commit" =~ ^[a-f0-9]{40}$ ]]; then exit 1; fi
version=$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version = "\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\)"/\1/p;}' rust/Cargo.toml | head -n 1)
if [[ -z "$version" ]]; then echo 'Missing workspace X.Y.Z version' >&2; exit 1; fi
sequence=$(git rev-list --first-parent --count HEAD)
if [[ ! "$sequence" =~ ^[1-9][0-9]*$ ]]; then exit 1; fi
if [[ "$channel" == stable ]]; then
  if [[ ${GITHUB_REF:-} == refs/heads/stable ]]; then
    [[ ${GITHUB_SHA:-} == "$commit" ]] || {
      echo 'Stable workflow checkout differs from the pushed stable commit' >&2; exit 1;
    }
  elif [[ $(git branch --show-current) != stable ]]; then
    test "$(git tag --points-at HEAD --list "v$version" | wc -l)" -eq 1 || {
      echo "Stable requires the stable branch or a v$version tag at HEAD" >&2; exit 1;
    }
  fi
  revision=0
else
  marker="version = \"${version}\""
  base=$(git log --first-parent -1 --format=%H -S"$marker" HEAD -- rust/Cargo.toml)
  if [[ ! "$base" =~ ^[a-f0-9]{40}$ ]]; then
    echo "No commit establishing Nightly base $version" >&2; exit 1
  fi
  revision=$(( $(git rev-list --first-parent --count "$base..HEAD") + 1 ))
fi
cargo run --quiet --locked --offline --manifest-path rust/Cargo.toml \
  -p iris-live-stt-release -- plan "$channel" "$version" "$sequence" "$revision" "$commit"
