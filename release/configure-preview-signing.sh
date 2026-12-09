#!/usr/bin/env bash
# Run once on a trusted machine with an authorized GitHub CLI login.
# The encrypted key and its password stay outside the source checkout.
set -euo pipefail
umask 077
repo=KobaProduction/tinyasr
dir="${TINYASR_SIGNING_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/tinyasr/signing}"
secret=TINYASR_SIGNING_BUNDLE
variable=TINYASR_SIGNING_CERT_SHA256

# Check permissions and existing configuration before generating anything.
secrets="$(gh api --paginate "repos/$repo/actions/secrets?per_page=100" --jq '.secrets[].name')"
variables="$(gh api --paginate "repos/$repo/actions/variables?per_page=100" --jq '.variables[] | select(.name=="TINYASR_SIGNING_CERT_SHA256") | .value')"
if printf '%s\n' "$secrets" | grep -Fxq "$secret" && [ -n "$variables" ]; then
    echo "Signing is already configured. Refusing to replace the existing key."
    exit 0
fi
mkdir -p "$dir"
chmod 700 "$dir"
key="$dir/tinyasr.p12"
password="$dir/password"
cert="$dir/certificate.der"
if [ ! -f "$key" ]; then
    if printf '%s\n' "$secrets" | grep -Fxq "$secret" || [ -n "$variables" ] || [ -e "$password" ]; then
        echo "Existing or incomplete configuration; recover the original key instead of generating a new one." >&2
        exit 1
    fi
    python3 -c 'import secrets; print(secrets.token_hex(32))' > "$password"
    keytool -genkeypair -storetype PKCS12 -keystore "$key" \
        -storepass:file "$password" -keypass:file "$password" \
        -alias tinyasr -keyalg RSA -keysize 3072 -validity 10000 \
        -dname "CN=TinyASR Preview, O=KobaProduction" >&2
fi
test -s "$password"
keytool -exportcert -alias tinyasr -keystore "$key" \
    -storepass:file "$password" -file "$cert" >&2
digest="$(sha256sum "$cert" | cut -d' ' -f1)"
if [ -n "$variables" ] && [ "$variables" != "$digest" ]; then
    echo "Configured certificate differs; refusing key rotation." >&2
    exit 1
fi
# Do not replace an existing secret, even after a partially completed setup.
if ! printf '%s\n' "$secrets" | grep -Fxq "$secret"; then
    python3 - "$key" "$password" <<'PY' | gh secret set "$secret" --repo "$repo"
import base64, json, pathlib, sys
key, password = map(pathlib.Path, sys.argv[1:])
print(json.dumps({"keystore": base64.b64encode(key.read_bytes()).decode("ascii"),
                  "password": password.read_text().strip()}))
PY
fi
if [ -z "$variables" ]; then
    gh api --method POST "repos/$repo/actions/variables" \
        --raw-field "name=$variable" --raw-field "value=$digest" >/dev/null
fi
echo "Signing configured. Certificate SHA-256: $digest"
echo "Keep a secure backup of $key and its password file. Never commit or share the private key."
