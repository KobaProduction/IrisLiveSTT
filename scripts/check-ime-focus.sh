#!/usr/bin/env bash
set -euo pipefail
repo="$(cd "$(dirname "$0")/.." && pwd)"
classes="$(mktemp -d)"
trap 'rm -rf "$classes"' EXIT
javac --release 17 -d "$classes" \
    "$repo/app/src/main/java/dev/tinyasr/app/ImeFocusPolicy.java" \
    "$repo/tests/ImeFocusPolicyTest.java"
java -cp "$classes" dev.tinyasr.app.ImeFocusPolicyTest
python3 - "$repo" <<'PY'
import sys
from pathlib import Path
repo=Path(sys.argv[1])
s=(repo/'app/src/main/java/dev/tinyasr/app/TinyAsrVoiceInputService.java').read_text()
assert 'onStartInput(EditorInfo attribute, boolean restarting)' in s
assert 'onStartInputView(EditorInfo info, boolean restarting)' in s
assert 'onFinishInputView(boolean finishingInput)' in s
assert 'onFinishInput()' in s
assert 'onUpdateSelection(' in s
assert 'onViewClicked(boolean focusChanged)' in s
assert 'handoffDraft' in s
assert 'lifecycle.postDelayed' in s
assert 'lifecycle.removeCallbacks' in s
assert 'active.clearTranscript()' in s
assert 'draft.selectionChanged(' in s
assert 'cancelDictation(false);' not in s.split('onUpdateSelection(', 1)[1].split('private static boolean permitsDictation',1)[0]
delete = s.split('private void deleteSelectedText()', 1)[1].split('private void updateActions()', 1)[0]
assert 'cancelDictation(false);' not in delete
assert 'handoffDraft(true)' in delete and 'bindDraft(editor)' in delete
print('IME focus: view handoff, bounded shutdown, no cursor-triggered cancel verified')
PY
