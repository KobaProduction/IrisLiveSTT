#!/usr/bin/env bash
# Fail-closed static checks for the Blazer-style main/stable release topology.
# No GitHub writes and no signing-secret reads.
set -euo pipefail
cd "$(dirname "$0")/.."
build=.github/workflows/build.yml
workflow=.github/workflows/releases.yml
publisher=release/publish-github.sh
sign=release/sign-android-apks.sh

# The separate debug workflow never signs, modifies releases, or consumes keys.
for forbidden in 'gh release create' 'gh release upload'     'ANDROID_RELEASE_SIGNING_BUNDLE' 'KOBA_SPEECH_ANDROID_SIGNING_KEY'     'release/publish-github.sh'; do
  if grep -Fq "$forbidden" "$build"; then
    echo "Debug workflow contains a release operation: $forbidden" >&2
    exit 1
  fi
done
grep -Fq 'workflow_dispatch:' "$build"
if grep -Eq '^  push:' "$build"; then
  echo 'Debug artifact workflow must not duplicate main/stable release builds' >&2
  exit 1
fi

for required in \
  '  push:' \
  "branches: [main, stable, 'ci/**']" \
  '  workflow_dispatch:' \
  'cancel-in-progress: false' \
  'name: Install pinned Rust/MSVC toolchain' \
  'name: Stage pinned offline speech models for Windows Setup' \
  'name: Build and verify Windows x64 setup' \
  'name: Sign with the original Android certificate' \
  'name: Verify signatures and package structure' \
  'name: Verify combined Windows and Android release bytes' \
  'artifact-ids:' \
  'needs: [preflight, windows, android]' \
  'secrets.ANDROID_RELEASE_SIGNING_BUNDLE' \
  'bash scripts/verify-local.sh' \
  'bash scripts/release-identity.sh' \
  'release/prepare-candidate.sh' \
  'release/publish-github.sh' \
  'group: iris-release-'; do
  grep -Fq -- "$required" "$workflow" || {
    echo "Missing release pipeline stage: $required" >&2; exit 1;
  }
done
if grep -Fq 'KOBA_SPEECH_ANDROID_SIGNING_KEY' "$workflow"; then
  echo 'Obsolete signing secret has been reintroduced' >&2; exit 1
fi
# Only main/stable may publish. SHA-bound CI branches run the *same* jobs,
# including signing and combined artifact validation, but never release upload.
grep -Fq 'source scripts/release-ref.sh' "$workflow"
grep -Fq 'refs/heads/main)' scripts/release-ref.sh
grep -Fq 'refs/heads/stable)' scripts/release-ref.sh
grep -Fq 'git/ref/heads/' "$workflow"
for required in   'refs/heads/main'   'source "$(dirname "$0")/publish-stable.sh"'   'gh release create nightly' '--latest=false'   'windows-x86_64'   'release-manifest.json' 'gh api -X PATCH'; do
  grep -Fq -- "$required" "$publisher" || {
    echo "Missing release publisher invariant: $required" >&2; exit 1;
  }
done
for required in 'expected_signer='   '37cb9adaa2932cad25cbc3a4f95c3fbf57be13eab8524dd9b7a7a33466c4d41e'   '"$zipalign" -f -p 4' '"$apksigner" sign'; do
  grep -Fq "$required" "$sign" || {
    echo "Original Android signing guard missing: $required" >&2; exit 1;
  }
done
stable=release/publish-stable.sh
for required in 'refs/heads/stable' 'gh release create "$tag" --repo "$repo" --verify-tag --draft' \
  "gh api -X PATCH" '-F draft=false' \
  'Stable release already exists; refusing to mutate it' \
  'Stable asset failed remote SHA-256 verification'; do
  grep -Fq -- "$required" "$stable" || {
    echo "Missing immutable Stable draft gate: $required" >&2; exit 1;
  }
done
if grep -Eq '^\[dependencies\]' rust/src/domain/Cargo.toml; then
  echo 'Domain may not declare platform dependencies' >&2; exit 1
fi
echo 'Release gates: main Nightly, stable branch, Windows and signed Android, explicit safe publication'
