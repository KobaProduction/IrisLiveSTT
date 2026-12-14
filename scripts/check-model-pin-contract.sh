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
# The Android build applies this reviewed patch to the pinned upstream tree.
# Locally verify that reversing the patch restores the exact original files;
# otherwise a source edit could pass Rust tests but fail Android packaging.
patch="$PWD/third_party/tinyasr/patches/0001-live-continuity.patch"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/src"
cp third_party/tinyasr/src/model.rs third_party/tinyasr/src/session.rs "$work/src/"
git -C "$work" apply --reverse --check "$patch"
git -C "$work" apply --reverse "$patch"
printf '%s  %s\n' \
  dc4cd020deeb13f2d211ea006de2c9b6236107974354d7235de0abd7ee98112a "$work/src/model.rs" \
  fcda8602c463477372338ef091656fa78c40e2cc328b3d3765d58616499857e3 "$work/src/session.rs" \
  | sha256sum --status --check -
echo 'Windows/Android pinned speech models and exact upstream+streaming patch verified'
