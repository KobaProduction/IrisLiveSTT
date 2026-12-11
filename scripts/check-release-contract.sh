#!/usr/bin/env bash
# Offline fake-package contract test. Nothing is signed, uploaded or published.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
printf 'synthetic full APK fixture\n' > "$work/full.apk"
printf 'synthetic core APK fixture\n' > "$work/core.apk"
commit=0000000000000000000000000000000000000000
for channel in stable nightly; do
  if [[ "$channel" = stable ]]; then
    revision=0; code=1091; tag=v1.1.1
    prefix='IrisLiveSTT-1.1.1-'
  else
    revision=3; code=1090; tag=nightly
    prefix='IrisLiveSTT-nightly-1.1.1.3-'
  fi
  plan=$(cargo run --quiet --locked --offline --manifest-path rust/Cargo.toml \
    -p iris-live-stt-release -- plan "$channel" 1.1.1 45 "$revision" "$commit")
  grep -Fqx "APP_RELEASE_TAG=$tag" <<< "$plan"
  grep -Fqx "APP_ANDROID_VERSION_CODE=$code" <<< "$plan"
  cargo run --quiet --locked --offline --manifest-path rust/Cargo.toml \
    -p iris-live-stt-release -- manifest "$channel" 1.1.1 45 "$revision" \
    "$commit" "$work/full.apk" "$work/core.apk" "$work/$channel.json"
  jq -e --arg ch "$channel" --arg commit "$commit" '
    (keys | sort) == (["channel", "commit", "packages", "schema", "sequence", "version"] | sort)
    and .schema == 3 and .version == "1.1.1" and .channel == $ch
    and .sequence == 45 and .commit == $commit
    and ((.packages | keys) == ["android", "android-core"])
  ' "$work/$channel.json" >/dev/null
  for entry in 'android full.apk android.apk' 'android-core core.apk android-core.apk'; do
    read -r key fixture suffix <<< "$entry"
    expected_size=$(stat -c%s "$work/$fixture")
    expected_sha=$(sha256sum "$work/$fixture" | cut -d' ' -f1)
    jq -e --arg key "$key" --arg name "$prefix$suffix" \
      --arg sha "$expected_sha" --argjson size "$expected_size" --argjson code "$code" '
      (.packages[$key] | keys | sort) == (["name", "size", "sha256", "version_code"] | sort)
      and .packages[$key].name == $name
      and .packages[$key].size == $size
      and .packages[$key].sha256 == $sha
      and .packages[$key].version_code == $code
    ' "$work/$channel.json" >/dev/null
  done
  windows="$work/${prefix}windows-x64-setup.exe"
  printf 'synthetic Windows x64 setup fixture: %s\n' "$channel" > "$windows"
  cargo run --quiet --locked --offline --manifest-path rust/Cargo.toml \
    -p iris-live-stt-release -- manifest "$channel" 1.1.1 45 "$revision" \
    "$commit" "$work/full.apk" "$work/core.apk" "$work/$channel-with-windows.json" "$windows"
  expected_size=$(stat -c%s "$windows")
  expected_sha=$(sha256sum "$windows" | cut -d' ' -f1)
  jq -e --arg name "$(basename "$windows")" --arg sha "$expected_sha" \
    --argjson size "$expected_size" '
    (.packages | keys | sort) == (["android", "android-core", "windows-x86_64"] | sort)
    and .packages["windows-x86_64"].name == $name
    and .packages["windows-x86_64"].size == $size
    and .packages["windows-x86_64"].sha256 == $sha
    and (.packages["windows-x86_64"] | has("version_code") | not)
  ' "$work/$channel-with-windows.json" >/dev/null
done
echo 'Windows/Android release manifests: channel identity, package names, SHA-256 and schema verified'

# Negative cases: bad sequence, stable revision and missing asset must fail.
if cargo run --quiet --locked --offline --manifest-path rust/Cargo.toml \
    -p iris-live-stt-release -- plan nightly 1.1.1 0 1 "$commit" >"$work/bad" 2>&1; then
  echo 'Invalid release sequence was accepted' >&2; exit 1
fi
if cargo run --quiet --locked --offline --manifest-path rust/Cargo.toml \
    -p iris-live-stt-release -- plan stable 1.1.1 45 3 "$commit" >"$work/bad" 2>&1; then
  echo 'Invalid Stable revision was accepted' >&2; exit 1
fi
if cargo run --quiet --locked --offline --manifest-path rust/Cargo.toml \
    -p iris-live-stt-release -- manifest nightly 1.1.1 45 3 "$commit" \
    "$work/missing.apk" "$work/core.apk" "$work/broken.json" >"$work/bad" 2>&1; then
  echo 'Missing APK was accepted' >&2; exit 1
fi
test ! -e "$work/broken.json"

# Verify the real staging workflow with a synthetic Windows installation
# inventory, update-feed digest and both Android APKs. No platform is executed.
mkdir "$work/package-nightly"
cp "$work/full.apk" "$work/package-nightly/iris-live-stt-full-debug.apk"
cp "$work/core.apk" "$work/package-nightly/iris-live-stt-core-debug.apk"
printf 'synthetic windows executable' > "$work/package-nightly/IrisLiveSTT.exe"
printf 'synthetic license file' > "$work/package-nightly/LICENSE"
printf 'synthetic notices' > "$work/package-nightly/THIRD_PARTY_NOTICES.md"
mkdir -p "$work/package-nightly/models"
printf 'TZF3 synthetic bundled model' > "$work/package-nightly/models/en-ru-uk.tzf"
printf 'synthetic Silero VAD' > "$work/package-nightly/models/silero_vad.onnx"
cargo run --quiet --locked --offline --manifest-path rust/Cargo.toml \
  -p iris-live-stt-windows-installer -- stage "$work/package-nightly" nightly 1.1.1 45 3 "$commit"
jq -e '([.files[].path] | index("models/en-ru-uk.tzf") != null) and
  ([.files[].path] | index("models/silero_vad.onnx") != null)' \
  "$work/package-nightly/app-owned-files.json" >/dev/null
windows="$work/package-nightly/IrisLiveSTT-nightly-1.1.1.3-windows-x64-setup.exe"
printf 'synthetic Windows setup' > "$windows"
cargo run --quiet --locked --offline --manifest-path rust/Cargo.toml \
  -p iris-live-stt-windows-installer -- feed "$work/package-nightly" "$windows"
release/prepare-candidate.sh nightly 1.1.1 45 3 "$commit" "$work/package-nightly" "$windows"
(cd "$work/package-nightly" && sha256sum -c checksums.txt)
test -s "$work/package-nightly/IrisLiveSTT-nightly-1.1.1.3-android.apk"
test -s "$work/package-nightly/IrisLiveSTT-nightly-1.1.1.3-android-core.apk"
test -s "$work/package-nightly/IrisLiveSTT-nightly-1.1.1.3-windows-x64-setup.exe"
jq -e '(.packages | has("windows-x86_64"))' "$work/package-nightly/release-manifest.json" >/dev/null
test ! -e "$work/package-nightly/iris-live-stt-full-debug.apk"
if release/prepare-candidate.sh nightly 1.1.1 45 3 "$commit" \
    "$work/package-nightly" >"$work/bad" 2>&1; then
  echo 'Repeated candidate packaging unexpectedly overwrote release assets' >&2
  exit 1
fi

# Publisher must refuse when invoked outside the repository Actions context.
if GITHUB_REPOSITORY='' bash release/publish-github.sh nightly nightly "$commit" \
    "$work/package-nightly" >"$work/bad" 2>&1; then
  echo 'GitHub publishing was allowed outside the repository workflow' >&2
  exit 1
fi
grep -q 'matching repository workflow' "$work/bad"
echo 'Offline staging/checksums and repository-scoped publication safeguard passed'
echo 'Negative release identity and asset validation: rejected as expected'
