#!/usr/bin/env bash
# Migrate the original Android signing bundle to a product-neutral GitHub secret.
# Never generate a new keystore or reveal bundle contents in logs.
set -euo pipefail
umask 077
repo="${GITHUB_REPOSITORY:-KobaProduction/IrisLiveSTT}"
if [[ "$repo" != 'KobaProduction/IrisLiveSTT' ]]; then
  echo 'Refusing signing-secret configuration for an unexpected repository' >&2
  exit 1
fi
bundle="${ANDROID_SIGNING_BUNDLE_FILE:-}"
if [[ -z "$bundle" || ! -f "$bundle" || ! -r "$bundle" ]]; then
  echo 'ANDROID_SIGNING_BUNDLE_FILE must point to the existing, backed-up signing bundle JSON' >&2
  exit 1
fi
if ! jq -e '(.password | type == "string" and length > 0) and (.keystore | type == "string" and length > 0)' "$bundle" >/dev/null; then
  echo 'Signing bundle structure is invalid' >&2
  exit 1
fi
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
jq -r '.password' "$bundle" > "$work/password"
jq -r '.keystore' "$bundle" | base64 --decode > "$work/original.p12"
test -s "$work/original.p12"
# Pin the real original certificate, not a new identity with the same alias.
digest="$("${KEYTOOL:-keytool}" -exportcert -storetype PKCS12 \
  -keystore "$work/original.p12" -storepass:file "$work/password" \
  -alias tinyasr | sha256sum | cut -d' ' -f1)"
if [[ "$digest" != '37cb9adaa2932cad25cbc3a4f95c3fbf57be13eab8524dd9b7a7a33466c4d41e' ]]; then
  echo 'Signing certificate differs from the original Android release identity; refusing' >&2
  exit 1
fi
if ! command -v gh >/dev/null; then
  echo 'GitHub CLI authorization is required to set the new repository-scoped secret' >&2
  exit 1
fi
gh secret set ANDROID_RELEASE_SIGNING_BUNDLE --repo "$repo" < "$bundle"
echo "Original Android signing bundle copied to generic secret name in $repo (certificate verified)."
