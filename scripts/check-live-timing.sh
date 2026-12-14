#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
classes="$(mktemp -d)"
trap 'rm -rf "$classes"' EXIT
javac --release 8 -d "$classes" \
    "$root/app/src/main/java/dev/tinyasr/app/LiveSessionTiming.java" \
    "$root/tests/LiveSessionTimingTest.java"
java -cp "$classes" dev.tinyasr.app.LiveSessionTimingTest

# Live dictation must not force a native-session restart on a wall-clock boundary.
if rg -n 'shouldRotate|STREAM_SEGMENT_MS|MAX_ROLLOVER_MS|nextSegment' \
    "$root/app/src/main/java/dev/tinyasr/app/LiveRecognition.java" \
    "$root/app/src/main/java/dev/tinyasr/app/LiveSessionTiming.java"; then
    echo "timed native-session rollover is forbidden in live dictation" >&2
    exit 1
fi
