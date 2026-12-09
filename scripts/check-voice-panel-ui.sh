#!/usr/bin/env bash
set -euo pipefail
repo="$(cd "$(dirname "$0")/.." && pwd)"
python3 - "$repo" <<'PY'
from pathlib import Path
import sys
import xml.etree.ElementTree as ET
root=Path(sys.argv[1])
source=(root/'app/src/main/java/dev/tinyasr/app/TinyAsrVoiceInputService.java').read_text()
assert source.index('panel.addView(levelView, levelParams)') < source.index('panel.addView(row, new LinearLayout.LayoutParams'), 'Meter must precede controls'
assert source.index('panel.addView(errorView);') < source.index('panel.addView(row, new LinearLayout.LayoutParams'), 'Error must precede controls'
assert 'setGravity(Gravity.CENTER)' in source
assert 'new LinearLayout.LayoutParams(0, dp(48), weight)' in source, 'All actions must use one 48dp height'
assert source.count('row.addView(button, actionLayout(weight))')==2, 'Text and icon actions need same geometry'
assert 'dp(40)' in source and 'dp(48)' in source
assert 'View.VISIBLE : View.INVISIBLE' in source, 'Meter must preserve action-row geometry'
assert 'settingsScroll.requestLayout()' in source
assert 'LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT' in source
assert 'collapseVoiceSettings()' in source
assert 'settingsScroll.setVisibility(View.GONE)' in source
assert 'onStartInput(EditorInfo attribute, boolean restarting)' in source
assert 'onViewClicked(boolean focusChanged)' in source
assert 'super.onViewClicked(focusChanged);' in source
assert 'collapseVoiceSettings();' in source.split('onViewClicked(boolean focusChanged)',1)[1].split('onUpdateSelection',1)[0]
assert 'onFinishInputView(boolean finishingInput)' in source
assert 'onUpdateSelection(' in source
assert 'if (moved && settingsScroll != null' in source
assert 'settings.setText("⚙")' not in source, 'Do not use platform-dependent emoji for settings'
assert 'ic_voice_tune' in source and 'ic_voice_close' in source
assert 'ic_voice_delete_selection' in source
assert 'selectionDelete.setVisibility(View.GONE)' in source
assert 'void deleteSelectedText()' in source
assert 'VoiceEditorActions.deleteSelection' in source
assert 'updateSelectionAction();' in source
assert 'view.setChecked(true)' in source and 'selected.isEmpty()' in source
assert 'manualChoices.setVisibility(automatic ? View.GONE : View.VISIBLE)' in source
assert 'prefs.setVoiceMeterEnabled(on);' in source and 'showMeterState();' in source
assert 'prefs.setLanguageSelection(pack, LanguagePolicy.AUTO)' in source
assert 'prefs.lastManualSelection(pack)' in source
assert 'record.setText(getString(R.string.voice_stop_languages' not in source
assert 'R.string.voice_stop_languages' not in source
assert 'setPositiveButton' not in source and 'setNegativeButton' not in source
assert 'settingsSurface.setCornerRadius' in source
assert 'this::togglePause' in source
assert 'active.pause()' in source and 'active.resume()' in source
assert 'R.string.voice_pause' in source and 'R.string.voice_resume' in source
assert 'stopDictation()' not in source
assert 'record.setText(R.string.voice_stop)' not in source
pause_body = source.split('private void togglePause()', 1)[1].split('private void clearField()', 1)[0]
assert 'returnToKeyboard' not in pause_body and 'requestHideSelf' not in pause_body
live = (root/'app/src/main/java/dev/tinyasr/app/LiveRecognition.java').read_text()
assert 'if (incremental && pauseRequested)' in live
assert 'mic.stop();' in live and live.count('mic.start(audioContext, input, captureStatus);') == 2
assert 'sink.apply(TinyAsr.nativeSessionFinish(session));' in live
assert 'endSegment(generation);' in live
assert 'while (pauseRequested && !stopping && !cancelled)' in live

for name in ('ic_voice_tune', 'ic_voice_close', 'ic_voice_delete_selection'):
    tree=ET.parse(root/f'app/src/main/res/drawable/{name}.xml')
    node=tree.getroot()
    ns='{http://schemas.android.com/apk/res/android}'
    assert node.get(ns+'width')=='24dp' and node.get(ns+'height')=='24dp'
    assert node.find('path').get(ns+'pathData')
print('Voice panel: pause/resume, ordering, selection delete, preferences, and icons verified')
PY
