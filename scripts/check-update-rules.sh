#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
classes="$(mktemp -d)"
trap 'rm -rf "$classes"' EXIT
javac --release 17 -d "$classes" \
    "$root/app/src/main/java/dev/tinyasr/app/UpdateRules.java" \
    "$root/tests/UpdateRulesTest.java"
java -cp "$classes" dev.tinyasr.app.UpdateRulesTest
