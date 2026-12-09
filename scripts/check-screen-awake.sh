#!/usr/bin/env bash
set -euo pipefail
repo="$(cd "$(dirname "$0")/.." && pwd)"
classes="$(mktemp -d)"
trap 'rm -rf "$classes"' EXIT
javac --release 17 -d "$classes" \
 "$repo/app/src/main/java/dev/tinyasr/app/ScreenAwakePolicy.java" \
 "$repo/tests/ScreenAwakePolicyTest.java"
java -cp "$classes" dev.tinyasr.app.ScreenAwakePolicyTest
python3 - "$repo" <<'PY'
from pathlib import Path
import sys
root=Path(sys.argv[1])
activity=(root/'app/src/main/java/dev/tinyasr/app/MainActivity.java').read_text()
ime=(root/'app/src/main/java/dev/tinyasr/app/TinyAsrVoiceInputService.java').read_text()
assert 'onStop()' in activity
stop=activity.split('protected void onStop()',1)[1].split('private void updateScreenAwake()',1)[0]
assert 'activityVisible = false;' in stop
assert 'stopLive();' in stop, 'Background Activity must release Live'
assert 'recorder.stop()' in stop, 'Background Activity must release WAV mic'
assert 'prefs.setLastResult(' in stop, 'Preserve Live text on exit'
assert 'updateScreenAwake();' in stop
assert 'ScreenAwakePolicy.activity(' in activity
assert 'WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON' in activity
assert 'WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON' in activity.split('clearFlags',1)[1]
assert 'ScreenAwakePolicy.keyboard(' in ime
assert 'setKeepScreenOn(' in ime
assert 'inputRoot = panel;' in ime
record=(root/'app/src/main/java/dev/tinyasr/app/WavRecorder.java').read_text()
stopper=record.split('public File stop()',1)[1].split('private static byte[] wavHeader',1)[0]
assert stopper.index('record.stop();') < stopper.index('thread.join('), 'Stop mic before waiting for read'
print('Screen on: lifecycle-scoped Activity flag and IME view policy wired')
PY
