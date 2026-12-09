#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
classes="$(mktemp -d)"
trap 'rm -rf "$classes"' EXIT
javac --release 8 -d "$classes" \
    "$root/app/src/main/java/dev/tinyasr/app/DictationDraft.java" \
    "$root/app/src/main/java/dev/tinyasr/app/IncrementalDictation.java" \
    "$root/tests/IncrementalDictationTest.java"
java -cp "$classes" dev.tinyasr.app.IncrementalDictationTest
