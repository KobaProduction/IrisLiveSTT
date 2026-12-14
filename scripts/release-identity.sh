#!/usr/bin/env bash
# Cargo X.Y.0 defines the line. First commit starts X.Y.1; every later
# first-parent commit increments the third number automatically.
set -euo pipefail
cd "$(dirname "$0")/.."
channel=${1:?stable or nightly}
case "$channel" in stable|nightly);; *) echo 'Expected stable or nightly' >&2; exit 2;; esac
if [[ -n $(git status --porcelain --untracked-files=normal) ]]; then
  echo 'Release requires a clean checkout' >&2
  exit 1
fi
commit=$(git rev-parse --verify HEAD)
[[ "$commit" =~ ^[a-f0-9]{40}$ ]] || exit 1
base=$(sed -n '/^\[workspace.package\]/,/^\[/{s/^version = "\([0-9][0-9]*\.[0-9][0-9]*\)\.0"/\1/p;}' rust/Cargo.toml | head -n 1)
[[ "$base" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]] || {
  echo 'Workspace version must be the X.Y.0 baseline' >&2
  exit 1
}
marker="version = \"${base}.0\""
anchor=$(git log --first-parent -1 --format=%H -S"$marker" HEAD -- rust/Cargo.toml)
[[ "$anchor" =~ ^[a-f0-9]{40}$ ]] || {
  echo "Missing commit introducing release baseline $base" >&2
  exit 1
}
sequence=$(( $(git rev-list --first-parent --count "$anchor..HEAD") + 1 ))
(( sequence >= 1 && sequence <= 999 )) || {
  echo 'Build number exhausted: bump the X.Y baseline' >&2
  exit 1
}
version="$base.$sequence"
if [[ "$channel" == stable ]]; then
  if [[ ${GITHUB_REF:-} == refs/heads/stable ||
        ${GITHUB_REF:-} == "refs/heads/ci/stable/$commit" ]]; then
    [[ ${GITHUB_SHA:-} == "$commit" ]] || {
      echo 'Stable workflow SHA mismatch' >&2
      exit 1
    }
  elif [[ $(git branch --show-current) != stable ]]; then
    git tag --points-at HEAD --list "v$version" | grep -Fxq "v$version" || {
      echo 'Stable requires stable branch or its exact release tag' >&2
      exit 1
    }
  fi
  revision=0
else
  revision=$sequence
fi
cargo run --quiet --locked --offline --manifest-path rust/Cargo.toml \
  -p iris-live-stt-release -- plan "$channel" "$version" "$sequence" "$revision" "$commit"
