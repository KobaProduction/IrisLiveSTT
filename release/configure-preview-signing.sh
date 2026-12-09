#!/usr/bin/env bash
# One-time Koba Speech Android signing setup. Use on a trusted machine.
set -euo pipefail
umask 077
repo=KobaProduction/tinyasr
secret=KOBA_SPEECH_ANDROID_SIGNING_KEY
dir="${KOBA_SPEECH_ANDROID_SIGNING_DIR:-${XDG_CONFIG_HOME:-$HOME/.config}/koba-speech/android-signing}"
key="$dir/tinyasr.p12"
password="$dir/password"

secrets="$(gh api --paginate "repos/$repo/actions/secrets?per_page=100" --jq '.secrets[].name')"
if printf '%s\n' "$secrets" | grep -Fxq "$secret"; then
    echo "Koba Speech Android signing secret already exists; refusing to replace it."
    exit 0
fi
if printf '%s\n' "$secrets" | grep -Fxq TINYASR_SIGNING_BUNDLE; then
    echo "Legacy signing secret exists; migrate the original key, do not generate a replacement." >&2
    exit 1
fi
mkdir -p "$dir"
chmod 700 "$dir"
if [ ! -f "$key" ]; then
    if [ -e "$password" ]; then
        echo "Password exists without its keystore; recover the original key." >&2
        exit 1
    fi
    python3 -c 'import secrets; print(secrets.token_hex(32))' > "$password"
    "${KEYTOOL:-keytool}" -genkeypair -storetype PKCS12 -keystore "$key" \
        -storepass:file "$password" -keypass:file "$password" \
        -alias tinyasr -keyalg RSA -keysize 3072 -validity 10000 \
        -dname "CN=Koba Speech, O=KobaProduction" >&2
fi
test -s "$key"
test -s "$password"
"${KEYTOOL:-keytool}" -list -storetype PKCS12 -keystore "$key" \
    -storepass:file "$password" -alias tinyasr >/dev/null
python3 - "$key" "$password" <<'PYTHON' | gh secret set "$secret" --repo "$repo"
import base64, json, pathlib, sys
key, password = map(pathlib.Path, sys.argv[1:])
print(json.dumps({"keystore": base64.b64encode(key.read_bytes()).decode("ascii"),
                  "password": password.read_text().strip()}))
PYTHON
echo "Koba Speech Android signing secret configured. Back up the key and password securely."
