#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
python3 - "$root" <<'PY'
from pathlib import Path
import sys
root=Path(sys.argv[1])
mic=(root/'app/src/main/java/dev/tinyasr/app/MicCapture.java').read_text()
live=(root/'app/src/main/java/dev/tinyasr/app/LiveRecognition.java').read_text()
ime=(root/'app/src/main/java/dev/tinyasr/app/TinyAsrVoiceInputService.java').read_text()
assert 'Build.VERSION.SDK_INT >= 30' in mic
assert '.setPrivacySensitive(false)' in mic
assert 'Build.VERSION.SDK_INT >= 29' in mic
assert 'registerAudioRecordingCallback' in mic
assert mic.index('registerRecordingObserver(context, attempt, status)') < mic.index('attempt.startRecording()'), 'Register audio policy callback before capture'
assert 'unregisterAudioRecordingCallback' in mic
assert 'isClientSilenced()' in mic
assert 'getClientAudioSessionId() == capture.getAudioSessionId()' in mic
assert 'if (n > 0 && running && !captureSilenced)' in mic
assert 'captureSilenced(boolean silenced)' in live
assert 'MicCapture.CaptureStatus captureStatus' in live
assert live.count('mic.start(audioContext, input, captureStatus);')==2
assert 'voice_microphone_silenced' in ime
assert 'active.clearTranscript();' in ime and 'draft.segmentEnded()' in ime
assert 'if (active != holder[0] || !visible)' in ime
print('Android audio sharing: callback, non-private capture, muted input handling and IME warning verified')
PY
