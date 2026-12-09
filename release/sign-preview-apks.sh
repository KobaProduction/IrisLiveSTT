#!/usr/bin/env bash
# The JSON signing bundle is provided on stdin by a GitHub Actions secret.
# The certificate digest is a separate public pin. Never fall back to debug
# signing when producing a preview release.
set -euo pipefail
umask 077
dist="${1:?usage: sign-preview-apks.sh <apk directory>}"
apksigner="${APKSIGNER:-${ANDROID_HOME:?ANDROID_HOME is required}/build-tools/34.0.0/apksigner}"
pin="${TINYASR_SIGNING_CERT_SHA256:?Configure TINYASR_SIGNING_CERT_SHA256 first}"
if [[ ! "$pin" =~ ^[a-f0-9]{64}$ ]]; then
    echo "Invalid signing certificate pin" >&2
    exit 1
fi
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
python3 - "$work" 3<&0 <<'PY'
import base64, json, os, pathlib, sys
root = pathlib.Path(sys.argv[1])
try:
    with os.fdopen(3, "r") as stream:
        bundle = json.load(stream)
    password = bundle["password"]
    if not isinstance(password, str) or not password or "\n" in password or "\r" in password:
        raise ValueError("Invalid password")
    (root / "key.p12").write_bytes(base64.b64decode(bundle["keystore"], validate=True))
    (root / "store-password").write_text(password + "\n")
    (root / "key-password").write_text(password + "\n")
except (ValueError, KeyError, TypeError):
    raise SystemExit("Missing or invalid TINYASR_SIGNING_BUNDLE")
PY
for name in tinyasr-core-debug.apk tinyasr-full-debug.apk; do
    apk="$dist/$name"
    test -s "$apk"
    "$apksigner" sign --ks "$work/key.p12" --ks-type PKCS12 \
        --ks-key-alias tinyasr --ks-pass "file:$work/store-password" \
        --key-pass "file:$work/key-password" --v4-signing-enabled false \
        --out "$work/$name" "$apk"
    digest="$("$apksigner" verify --print-certs "$work/$name" \
        | sed -n 's/^Signer #[0-9][0-9]* certificate SHA-256 digest: //p')"
    if [ "$digest" != "$pin" ]; then
        echo "APK signer does not match the pinned certificate; refusing release" >&2
        exit 1
    fi
done
# Only replace the staging APKs after both signatures passed.
for name in tinyasr-core-debug.apk tinyasr-full-debug.apk; do
    mv "$work/$name" "$dist/$name"
done
printf '%s\n' "$pin" > "$dist/signing-certificate.sha256"
