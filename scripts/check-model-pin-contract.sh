#!/usr/bin/env bash
# Read-only source contract: one pinned TZF3/Silero catalogue used by the
# Windows/Android staging, Windows user-install, and NSIS packaging scripts.
set -euo pipefail
cd "$(dirname "$0")/.."
pins=scripts/pinned-models.json
revision=$(sed -n 's/^REV="\([a-f0-9]\{40\}\)"/\1/p' scripts/build-engine.sh)
[[ "$revision" =~ ^[a-f0-9]{40}$ ]]
jq -e --arg rev "$revision" '
  (keys | sort) == ["models","source_revision"]
  and .source_revision == $rev
  and (.models | length) == 3
  and ([.models[].name] | sort) == ["en-fa.tzf","en-ru-uk.tzf","silero_vad.onnx"]
  and all(.models[];
    ((keys | sort) == ["compressed","name","sha256","size"])
    and (.name | type == "string")
    and .compressed == (.name + ".gz")
    and (.sha256 | type == "string" and test("^[a-f0-9]{64}$"))
    and (.size | type == "number" and . > 10000 and . < 134217728))
' "$pins" >/dev/null
for script in scripts/stage-android-models.ps1 scripts/install-windows-models.ps1 scripts/package-windows.ps1; do
  grep -Fq "'pinned-models.json'" "$script" || {
    echo "Missing single pinned model source: $script" >&2
    exit 1
  }
  if grep -Eq '[a-f0-9]{64}' "$script"; then
    echo "Duplicated pinned model digest outside the canonical catalogue: $script" >&2
    exit 1
  fi
done
echo 'Windows/Android pinned speech model catalogue: one source, names, SHA-256 and sizes checked'
