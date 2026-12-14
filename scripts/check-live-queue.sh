#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
classes="$(mktemp -d)"
trap 'rm -rf "$classes"' EXIT
javac --release 8 -d "$classes" \
    "$root/app/src/main/java/dev/tinyasr/app/LiveAudioQueue.java" \
    "$root/app/src/main/java/dev/tinyasr/app/LiveAudioBatch.java" \
    "$root/tests/LiveAudioQueueTest.java" \
    "$root/tests/LiveAudioBatchTest.java"
java -cp "$classes" dev.tinyasr.app.LiveAudioQueueTest
java -cp "$classes" dev.tinyasr.app.LiveAudioBatchTest
