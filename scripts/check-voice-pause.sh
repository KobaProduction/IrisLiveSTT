#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
classes="$(mktemp -d)"
trap 'rm -rf "$classes"' EXIT
javac --release 17 -d "$classes" \
    "$root"/tests/voice_pause/android/content/Context.java \
    "$root"/tests/voice_pause/android/os/*.java \
    "$root"/tests/voice_pause/dev/tinyasr/app/*.java \
    "$root"/app/src/main/java/dev/tinyasr/app/LiveSessionTiming.java \
    "$root"/app/src/main/java/dev/tinyasr/app/LiveAudioQueue.java \
    "$root"/app/src/main/java/dev/tinyasr/app/LiveAudioBatch.java \
    "$root"/app/src/main/java/dev/tinyasr/app/LiveRecognition.java
java -cp "$classes" dev.tinyasr.app.VoicePauseIntegrationTest
