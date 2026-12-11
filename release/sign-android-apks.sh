#!/usr/bin/env bash
# The JSON signing bundle is provided on stdin by a GitHub Actions secret.
# Both APK flavors must be signed with the same keystore identity. No
# separate public certificate Actions variable or release artifact is needed.
# Never fall back to debug signing for Stable or Nightly releases.
set -euo pipefail
umask 077
dist="${1:?usage: sign-android-apks.sh <apk directory>}"
apksigner="${APKSIGNER:-${ANDROID_HOME:?ANDROID_HOME is required}/build-tools/34.0.0/apksigner}"
zipalign="${ZIPALIGN:-${ANDROID_HOME:?ANDROID_HOME is required}/build-tools/34.0.0/zipalign}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
# Decode the existing GitHub Actions bundle without Python.
# All data stays in a mode-0700 temporary directory and is never logged.
cat > "$work/bundle.json"
if ! jq -e '
  (.password | type == "string" and length > 0 and (contains("\n") | not) and (contains("\r") | not)) and
  (.keystore | type == "string" and length > 0)
' "$work/bundle.json" >/dev/null; then
  echo "Missing or invalid Android release signing bundle" >&2
  exit 1
fi
jq -r '.password' "$work/bundle.json" > "$work/store-password"
cp "$work/store-password" "$work/key-password"
jq -rj '.keystore' "$work/bundle.json" | base64 --decode > "$work/key.p12"
test -s "$work/key.p12"
# Public fingerprint of the original verified Android signing identity.
# This is NOT a second Actions secret, certificate file or variable.
# A replacement keystore must not silently break installed user updates.
expected_signer='37cb9adaa2932cad25cbc3a4f95c3fbf57be13eab8524dd9b7a7a33466c4d41e'
signer=""
for name in iris-live-stt-core-debug.apk iris-live-stt-full-debug.apk; do
    apk="$dist/$name"
    test -s "$apk"
    # Zip-align before APK signature schemes v2/v3 are applied. A signed APK
    # must never be modified or zipaligned after signing.
    "$zipalign" -f -p 4 "$apk" "$work/aligned-$name"
    "$apksigner" sign --ks "$work/key.p12" --ks-type PKCS12 \
        --ks-key-alias tinyasr --ks-pass "file:$work/store-password" \
        --key-pass "file:$work/key-password" --v4-signing-enabled false \
        --out "$work/$name" "$work/aligned-$name"
    digest="$("$apksigner" verify --print-certs "$work/$name" \
        | sed -n 's/^Signer #[0-9][0-9]* certificate SHA-256 digest: //p')"
    if [[ ! "$digest" =~ ^[a-f0-9]{64}$ ]]; then
        echo "Could not verify APK signer; refusing release" >&2
        exit 1
    fi
    if [ "$digest" != "$expected_signer" ]; then
        echo "Android signing key differs from the original release identity" >&2
        exit 1
    fi
    if [ -n "$signer" ] && [ "$digest" != "$signer" ]; then
        echo "Different signers across APK flavors; refusing release" >&2
        exit 1
    fi
    signer="$digest"
done
# Only replace the staging APKs after both signatures passed.
for name in iris-live-stt-core-debug.apk iris-live-stt-full-debug.apk; do
    mv "$work/$name" "$dist/$name"
done
