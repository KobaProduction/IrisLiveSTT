#!/usr/bin/env bash
# Offline executable contract test against the actual, immutable Preview 9 source.
set -euo pipefail
cd "$(dirname "$0")/.."
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
# The original Preview 9 commit remains in main history even after
# deleting obsolete public Preview releases and tags.
ref='c34f3eebfd95d309c4d771a77b2ab503361c445d'
git show "$ref:app/src/main/java/dev/tinyasr/app/UpdateRules.java" > "$work/UpdateRules.java"
git show "$ref:app/src/main/java/dev/tinyasr/app/ReleaseUpdater.java" > "$work/ReleaseUpdater.java"
grep -Fq 'https://github.com/KobaProduction/tinyasr/releases/download/' "$work/ReleaseUpdater.java"
grep -Fq 'https://api.github.com/repos/KobaProduction/tinyasr/releases' "$work/ReleaseUpdater.java"
cat > "$work/LegacyBridgeContract.java" <<'JAVA'
package dev.tinyasr.app;
public final class LegacyBridgeContract {
    public static void main(String[] args) {
        if (!UpdateRules.releaseTag("koba-v2.2-voice-preview.10"))
            throw new AssertionError("Preview 9 rejects proposed bridge tag");
        if (UpdateRules.releaseTag("v2.2") || UpdateRules.releaseTag("nightly"))
            throw new AssertionError("Preview 9 incorrectly understands the new channels");
        if (!"tinyasr-full-debug.apk".equals(UpdateRules.assetName("dev.tinyasr.app")))
            throw new AssertionError("Existing full app requires legacy filename");
        if (!"tinyasr-core-debug.apk".equals(UpdateRules.assetName("dev.tinyasr.app.core")))
            throw new AssertionError("Existing core app requires legacy filename");
        if (!"a".repeat(64).equals(UpdateRules.checksumFor(
                "" + "a".repeat(64) + "  tinyasr-core-debug.apk\n", "tinyasr-core-debug.apk")))
            throw new AssertionError("Legacy Atom checksum contract changed");
        System.out.println("Preview 9 source contract: bridge tag, APK names, checksums pass");
    }
}
JAVA
javac --release 17 -d "$work/classes" "$work/UpdateRules.java" "$work/LegacyBridgeContract.java"
java -cp "$work/classes" dev.tinyasr.app.LegacyBridgeContract
# Synthetic signed-APK tool stubs exercise packaging control flow only;
# they are NOT cryptographic/Android SDK acceptance evidence.
printf 'fake full signed APK\n' > "$work/full.apk"
printf 'fake core signed APK\n' > "$work/core.apk"
cat > "$work/apksigner" <<'SHELL'
#!/usr/bin/env bash
[[ "$1" == verify && "$2" == --print-certs ]] || exit 1
if [[ ${FAKE_BRIDGE_INVALID:-} == signer ]]; then echo 'Signer #1 certificate SHA-256 digest: 0000000000000000000000000000000000000000000000000000000000000000'; else echo 'Signer #1 certificate SHA-256 digest: 37cb9adaa2932cad25cbc3a4f95c3fbf57be13eab8524dd9b7a7a33466c4d41e'; fi
SHELL
cat > "$work/apkanalyzer" <<'SHELL'
#!/usr/bin/env bash
[[ "$1" == manifest ]] || exit 1
case "$2" in
  application-id)
    if [[ "$3" == *full.apk ]]; then echo dev.tinyasr.app; else echo dev.tinyasr.app.core; fi
    ;;
  version-code)
    if [[ ${FAKE_BRIDGE_INVALID:-} == version ]]; then echo 33; else echo 1091; fi
    ;;
  version-name) echo 2.2 ;;
  *) exit 1 ;;
esac
SHELL
chmod +x "$work/apksigner" "$work/apkanalyzer"
bridge=(release/prepare-legacy-bridge.sh 'koba-v2.2-voice-preview.10' 45 "$work/full.apk" "$work/core.apk")
APKSIGNER="$work/apksigner" APKANALYZER="$work/apkanalyzer" "${bridge[@]}" "$work/staged" >/dev/null
(cd "$work/staged" && sha256sum -c checksums.txt >/dev/null)
for name in tinyasr-full-debug.apk tinyasr-core-debug.apk checksums.txt; do
  test -s "$work/staged/$name"
done
if APKSIGNER="$work/apksigner" APKANALYZER="$work/apkanalyzer" "${bridge[@]}" "$work/staged" >/dev/null 2>&1; then
  echo 'Legacy staging overwrote an existing candidate' >&2; exit 1
fi
for invalid in signer version; do
  if FAKE_BRIDGE_INVALID="$invalid" APKSIGNER="$work/apksigner" APKANALYZER="$work/apkanalyzer" \
       "${bridge[@]}" "$work/reject-$invalid" >/dev/null 2>&1; then
    echo "Rejected $invalid accepted by the bridge packager" >&2; exit 1
  fi
  test ! -e "$work/reject-$invalid"
done
if APKSIGNER="$work/apksigner" APKANALYZER="$work/apkanalyzer" \
    release/prepare-legacy-bridge.sh 'koba-v2.2-voice-preview.9' 45 \
    "$work/full.apk" "$work/core.apk" "$work/invalid-tag" >/dev/null 2>&1; then
  echo 'Existing preview tag was accepted as a new bridge' >&2; exit 1
fi
echo 'Legacy bridge: synthetic offline staging, checksum and negative guards pass'
