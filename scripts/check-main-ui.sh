#!/usr/bin/env bash
set -euo pipefail
repo="$(cd "$(dirname "$0")/.." && pwd)"
python3 - "$repo" <<'PY'
from pathlib import Path
import sys
import xml.etree.ElementTree as ET
root=Path(sys.argv[1])
xml=ET.parse(root/'app/src/main/res/layout/activity_main.xml')
android='{http://schemas.android.com/apk/res/android}'
parent={child:node for node in xml.iter() for child in node}
controls={el.get(android+'id'):el for el in xml.iter() if el.get(android+'id')}
for rid in ('@+id/pick','@+id/rec','@+id/live','@+id/copy','@+id/saveBtn',
            '@+id/shareBtn','@+id/clearResultBtn'):
    assert rid in controls,rid
pick,rec,live=[controls['@+id/'+x] for x in ('pick','rec','live')]
assert parent[pick] is parent[rec], 'File/Record should occupy two equal columns'
assert parent[live] is parent[parent[pick]], 'Live action must use full section width'
assert len(parent[pick].findall('Button'))==2, 'Never place three long captions in one row'
copy,save,share,clear=[controls['@+id/'+x] for x in ('copy','saveBtn','shareBtn','clearResultBtn')]
assert parent[copy] is parent[save] and parent[share] is parent[clear]
assert parent[copy] is not parent[share], 'Result actions must be 2x2'
assert len(parent[copy].findall('Button'))==2
assert len(parent[share].findall('Button'))==2
for widget in (pick,rec,live,copy,save,share,clear):
    assert widget.get(android+'layout_height')=='48dp'
style=ET.parse(root/'app/src/main/res/values/themes.xml')
button=next(s for s in style.getroot() if s.tag=='style' and s.get('name')=='Button')
items={i.get('name'):i.text for i in button}
assert items.get('android:textAllCaps')=='false'
assert items.get('android:maxLines')=='1'
assert items.get('android:ellipsize')=='end'
assert items.get('android:background')=='@drawable/bg_action_button'
assert items.get('android:textSize')=='13sp'
for drawable in ('bg_action_button','bg_action_button_primary','bg_transcript'):
    ET.parse(root/f'app/src/main/res/drawable/{drawable}.xml')
activity=(root/'app/src/main/java/dev/tinyasr/app/MainActivity.java').read_text()
assert 'clearResultView.setOnClickListener(v -> clearResult())' in activity
body=activity.split('private void clearResult()',1)[1].split('private void copyResult()',1)[0]
assert 'liveRecognition.clearTranscript();' in body
assert 'prefs.setLastResult("", "")' in body
assert 'outView.setText(' in body and 'partialView.setText("")' in body
assert 'cancelDictation' not in body and 'stopLive()' not in body
assert 'check(missing, clearResultView, "clearResultBtn")' in activity
print('Main UI: two-column actions, primary buttons, readable styling and nonstopping transcript clear verified')
PY
