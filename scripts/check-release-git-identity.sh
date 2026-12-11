#!/usr/bin/env bash
# Disposable local Git history validates the first-parent Nightly/Stable scheme.
# No push, no network, no release, no mutation of the actual checkout.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/rust" "$work/scripts" "$work/third_party/tinyasr/src"
cp .gitignore "$work/.gitignore"
cp rust/Cargo.toml rust/Cargo.lock rust/clippy.toml "$work/rust/"
cp -r rust/src rust/tools "$work/rust/"
# The release CLI needs path dependency *metadata* for Cargo resolution, not
# vendored ASR sources. Do not copy/format/rebuild the actual tinyasr engine
# during this disposable Git identity fixture.
cp third_party/tinyasr/Cargo.toml "$work/third_party/tinyasr/Cargo.toml"
printf 'pub fn synthetic_fixture() {}\n' > "$work/third_party/tinyasr/src/lib.rs"
cp scripts/release-identity.sh "$work/scripts/"
cd "$work"
# The disposable fixture has its own synthetic HEAD and branch. Never let
# the calling GitHub Actions branch/SHA impersonate this test repository.
unset GITHUB_REF GITHUB_SHA
git init --quiet -b main
git add .gitignore rust scripts third_party
GIT_AUTHOR_NAME='Local Release Fixture' \
GIT_AUTHOR_EMAIL='fixture@example.invalid' \
GIT_COMMITTER_NAME='Local Release Fixture' \
GIT_COMMITTER_EMAIL='fixture@example.invalid' \
  git commit --quiet -m 'synthetic base 1.1.1'
nightly=$(bash scripts/release-identity.sh nightly)
grep -Fxq 'APP_RELEASE_TAG=nightly' <<< "$nightly"
grep -Fxq 'APP_RELEASE_REVISION=1' <<< "$nightly"
grep -Fxq 'APP_ANDROID_VERSION_CODE=1002' <<< "$nightly"
# Stable uses its own promotion branch. It must not depend on a precreated tag.
git branch stable
git switch --quiet stable
stable=$(bash scripts/release-identity.sh stable)
grep -Fxq 'APP_RELEASE_TAG=v1.1.1' <<< "$stable"
grep -Fxq 'APP_RELEASE_REVISION=0' <<< "$stable"
grep -Fxq 'APP_ANDROID_VERSION_CODE=1003' <<< "$stable"
git switch --quiet main
# The immutable tag is still an accepted input for a tag-based manual fixture.
git tag v1.1.1
grep -Fxq 'APP_RELEASE_TAG=v1.1.1' <<< "$(bash scripts/release-identity.sh stable)"
printf '# unfinished change\n' >> rust/Cargo.toml
if bash scripts/release-identity.sh nightly >/dev/null 2>&1; then
  echo 'Dirty working tree was accepted for release identity' >&2
  exit 1
fi
echo 'Synthetic local Git: first-parent Nightly/Stable codes and dirty-tree refusal verified'
