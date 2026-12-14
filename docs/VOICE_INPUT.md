# Voice input and live integration verification

## Fixed Android integration defects

- The previous activity submitted both live audio pushes and finalization
  through `Engine.submit(null, ...)`. `Engine.ensure` needs a model path and
  calls `packPath.equals(loadedPath)` with a resident model, so these jobs
  failed before processing audio. The error was silently discarded for pushes.
- The previous RecognitionService created the native session on its worker but
  called native push directly on the microphone thread. It also chose the
  alphabetically first pack regardless of the activity selection.
- The replacement `LiveRecognition` holds the entire session on the
  shared engine thread. PCM is copied into an ordered FIFO and coalesced into
  400 ms TinyASR pushes (four 100 ms microphone reads). The microphone remains active while the engine
  drains backlog. Pause/Stop drain the FIFO before finishing the current
  session; Stop then pushes 400 ms of silence and frees the session. A second
  live client is rejected while another is active. Queue high-water marks and
  actual ingress failures are logged.
- A single per-model recognition selection is based on actual native metadata:
  Auto uses all languages; an explicit set uses only those languages. One
  language pins recognition and multiple languages permit detection within
  that set. An empty/stale selection is rejected rather than being passed
  as native "all languages". Legacy Auto + allowlist migrates to the
  explicit subset, preserving restrictions. RecognitionService follows this
  same setting rather than silently narrowing Auto or overriding selections
  based on a caller's language extra.
- The auxiliary voice IME sends provisional text to the active editor using
  `InputConnection.setComposingText`; Stop replaces that span using
  `commitText` and returns to the previous keyboard. Explicit cancellation
  clears only the composing draft. If the editor moves its cursor or loses
  composition, the session stops or falls back to final insertion without duplicating
  already-inserted text. Password and non-text fields are excluded. API 31+
  RecognitionService capture uses the calling app's permission attribution.

## Activity lifetime, screen wake and native ownership

- Main Activity Live/Record is foreground-scoped. When the Activity leaves the
  screen, its `onStop` gracefully stops Live and releases the mic, preserving
  already recognized words in local preferences. A WAV recording is closed to
  release the mic and offered for transcription on return; it is not decoded
  secretly in the background. This avoids monopolizing the engine when the
  user switches to Iris Live's voice keyboard in another app.
- `LiveRecognition` still serializes all native use on `Engine`'s single worker.
  If Activity Live already requested Stop, the voice keyboard may reserve the
  next slot; it never runs the native model handle concurrently. Handoff and
  native/mic cleanup are exercised in host fake-microphone integration tests.
- The visible Activity requests `FLAG_KEEP_SCREEN_ON` only while Live/Record
  captures; Stop/background releases it. The visible voice IME calls
  `View.setKeepScreenOn` while actively listening, not when paused. The IME
  request may not prevent a *host application's* screen lock on every OEM.
  A true background/screen-off recording service would need a separate
  microphone foreground-service implementation, notification, privacy policy,
  and actual Android device acceptance. It is not enabled by these changes.

## Voice-only keyboard and continuous dictation

- Both registered input methods are **voice-only**. The non-auxiliary keyboard
  can be chosen as the default; neither method renders physical letter keys.
- The main row has **Clear Field**, **Pause / Resume**, Close (×), Settings
  (sliders), plus a Backspace action only while the host editor has selected
  text. Pause releases the microphone but keeps the IME and committed words.
  Resume restarts the mic into the same active editor with no duplicate text.
  The action never shows language abbreviations; a status message only appears
  for errors, not for normal Live mode.
- Normal cursor movement and focus switches between eligible text fields do
  not cancel the native recognizer. The old editor's visible composing text is
  preserved; pending callbacks are invalidated with an epoch and a fresh short
  hypothesis targets the current InputConnection. If Android hides the IME,
  shutdown is delayed only by a bounded 850 ms field-transition window. A
  password or non-text field immediately stops recording for safety. Existing
  words remain in their original field; later words appear at the new cursor.
- Live interim text is written into the application's field. Finalized phrases
  are committed only once, and the next short hypothesis replaces just its
  composing span. Already committed words are never copied over again.
- Clear Field calls a native recognition reset through the engine thread and
  clears the active editor without stopping the microphone. Old callback events
  carry a generation number and cannot reinsert pre-clear words. Unsupported
  editors report an error rather than simulating destructive input.
- Android may prioritize a screen recorder's mic input and deliver silence to
  another recording app (Android 10+ audio sharing policy). On Android 11+
  `AudioRecord` explicitly uses a non-privacy-sensitive capture request. On
  Android 10+ it observes `AudioRecordingConfiguration.isClientSilenced()`;
  the voice IME warns when Android mutes its mic, does not send muted PCM to
  the recognizer, and resumes input when the OS restores the mic. This cannot
  override system audio ownership. For screencasts, turn off **microphone**
  capture in the screen recorder (choose internal/system audio if needed).
  On older Android versions, concurrent capture may not be possible at all.
- The voice IME has no fixed duration or silence timeout. One native session
  remains active throughout each uninterrupted recording run; only an explicit
  Pause/Resume resets it. There is no timed 45/75-second rollover and no
  microphone restart at sentence boundaries. The capture FIFO preserves every
  accepted chunk in order. At a confirmed sentence-ending pause, TinyASR performs
  one bounded active-language re-decode, commits that sentence, and continues
  with the same stream session. Pause/Stop drain queued PCM before finalization.
  Android lifecycle and hardware resource limits still apply. The generic
  RecognitionService retains its existing 60 s / 4 s stop policy for external
  clients.
- Close (×) cancels the recording and discards only an uncommitted composing
  hypothesis; already finalized words remain in the editor. The default voice
  keyboard hides its IME, and the auxiliary input returns to the previous IME.
  Pause/Resume never closes the keyboard. The generic RecognitionService and
  the activity's Live button retain their independent Stop behavior.
- Russian and English application strings follow Android system language.
- The main activity groups long action labels into two-column rows, never
  three cramped columns. Transcript actions include Clear, which clears the
  activity's visible and saved text and resets live recognition without
  interrupting the microphone. The main action backgrounds are uniform,
  compact and rounded; long labels use one line with safe truncation.
- The voice panel places the level meter **above** all controls. The 40dp
  meter reserves its layout slot even when disabled so controls never jump.
  The settings panel wraps its contents (with a scrollable maximum height)
  instead of leaving a fixed-height empty strip. It collapses when a new
  editor receives focus, when its cursor moves out of the panel, when the
  Android editor reports a click even without a cursor move, or when the
  user taps a main IME action. Some custom WebView editors may not report
  same-cursor clicks through Android's optional onViewClicked callback. Clear is on
  the left, Pause/Resume in the middle, and Close (×) and Settings (sliders)
  on the right. Every control uses the same fixed 48dp footprint, including
  vector icons rather than system-font symbols. The action row is last in the
  IME layout to avoid clipping below the meter or settings content. The default
  voice keyboard's Close hides the IME; the auxiliary input returns to the
  previous keyboard. Settings expands inside a rounded IME card. The meter
  toggle takes effect immediately, no OK button required. Auto hides all
  manual language checkboxes; switching to Manual restores the previous
  explicit language selection (or chooses the model's first language). Manual
  checkboxes save immediately but affect the next native speech session.
  Selecting text in a host editor reveals a dedicated delete-selection action
  which cannot erase an unselected word or the whole field.
- The app offers a manual GitHub Releases updater with a dedicated modal for
  checking, failures, retries, downloads and Android installer confirmation.
  The transcription status area never displays updater errors. On a network
  error, the dialog can open Android app settings so the user can enable an
  OEM-specific per-app mobile-data switch; the INTERNET manifest permission is
  not a runtime permission and cannot override that system toggle. When the API
  hostname cannot resolve, the updater tries the `github.com` public Atom
  release feed and the same release's published SHA-256 checksums. Downloads
  are opt-in and verified by SHA-256, package ID, signer identity and version
  code before the standard Android installer requests user confirmation. Networking is allowed
  for this action only; no background update checks or telemetry are sent.
  Because `REQUEST_INSTALL_PACKAGES` is subject to Google Play policy, the
  current updater targets sideloaded GitHub APK distribution. A future Play
  Store build may need to delegate updates to the Play installer instead.

## Windows desktop — global external-editor dictation

The Windows Rust platform uses **Ctrl+Alt+Space** to start external dictation,
then to stop the microphone, drain queued PCM in order, finish the native ASR
and insert the final text before closing the OSD. **Ctrl+Alt+P** separately
pauses/resumes recording. There is also a compact,
**responsive OSD** centered near the lower edge of the current monitor. It
shows waveform, active elapsed time (excluding explicit pauses), finalized
word count, configured recognition languages, editor-delivery latency and
Pause/Resume/Stop controls. When **Show Peak/RMS diagnostics** is enabled, a
compact numeric Peak/RMS readout appears above the waveform. It does **not**
display recognition hypotheses or `REC`. Metrics stay in memory and never
include audio/text uploads.
The keyboard shortcut outside an eligible text field is a normal no-op, not an error dialog. A dedicated
`iris-editor-input` thread captures the currently focused Windows UI Automation
editor before starting `VoiceKeyboard`, so the egui thread never waits for a
host application's COM calls.

The command is asynchronous: the UI retains the editor during the pending
Start phase, **never** treating a still-`Idle` snapshot as completed Stop.
Only an acknowledged completed Finalize and delivered editor revision clear
the target and dismiss OSD. Toggling while Start is pending queues Finalize
after capture becomes active. Pause/Resume uses its own hotkey and the OSD
button; all actions share the same serialized session owner.
The OSD renders WASAPI level history and counters, an explicit ASR-model
busy/decoding/finalizing indicator and an editable model-language chip,
without recognition text. Editing languages pauses voice capture, then
applies the active model's policy while paused and resumes when the editor
is dismissed. OSD actions wake the hidden root viewport to process typed
commands; microphone activity coalesces repaint requests at 40 ms intervals.
The parent eframe `logic` pass owns session state but never creates viewports:
`show_viewport_deferred` runs from `App::ui`, using `RequestPaintWhileHidden`
when the main application window is minimized or hidden.
External-editor text is not mirrored in the main transcript view. Closing the
main window leaves OSD/hotkey/tray alive.

Both interim and final ASR deltas are sent directly to the captured external
editor by its dedicated UI Automation thread; no OSD/main-app transcript is
used as an intermediate output. Where the editor exposes a collapsed UIA
TextPattern selection, provisional words are shown immediately and the writer
verifies the exact Iris-owned text preceding the caret before replacing it.
Only the changed suffix is delivered (rather than retyping each full interim
hypothesis), and queued obsolete partial revisions are coalesced. When
selection verification is unavailable, the writer safely falls back to
finalized-only insertion (no destructive blind Backspace or clipboard).
Recoverable verification failures are retried with the newest revision.
If the editor cannot safely accept any more input, the voice session **pauses
without closing the OSD**, retaining finalized words; the operator may focus
a supported editor and Resume, explicitly reattaching it. A brief silence
is never interpreted as an explicit Stop. Password/disabled targets are
excluded. Real Windows acceptance remains required for Notepad, Chrome and
rich editors.

Windows PCM is converted to 16 kHz mono with a causal windowed-sinc
anti-aliasing low-pass when downsampling from higher-rate capture formats.
The callback passes 80 ms packets, rather than holding them for a whole
320 ms model window, and avoids a temporary PCM allocation per callback.
The decoder can use up to four CPU cores for its expensive native steps,
while still owning exactly one model/session thread. The desktop Settings
screen shows active microphone name, native sample rate/channels/format,
Peak and RMS plus clipping and drop counters; Home/Dictation shows the live
levels and counters during active capture when diagnostics are enabled (no
stored microphone audio). The `SpeechApplication`/`client-core` sends new GUI
snapshots only when text,
phase or error changes, avoiding allocations and repaints on identical/silent
WASAPI packets. The UIA worker measures delivery latency; the WASAPI adapter
counts dropped audio chunks and exposes the figure in OSD diagnostics. These
metrics do **not** yet measure acoustic onset-to-text latency or establish
hardware performance. After Pause or emergency Stop, in-flight WASAPI PCM
queued on the worker is discarded without false errors. By contrast,
`Intent::Finalize` reserves a slot *after* accepted PCM, rejects new audio and
then flushes final model words. If UI Automation cannot deliver text safely,
this must fail closed instead of claiming success. Restarting resumes a
serialized active capture; hotkey/OSD never takes
microphone ownership directly from the UI.

**Acceptance boundary:** source tests and Windows CI compile/installer tests
do not establish full external-editor behavior. Validate in Notepad, Chrome
input/textarea/contenteditable, different DPI, focus changes, sustained
speech, Pause/Resume/Stop, accidental OSD activation, and password and
elevated/UIPI-protected input fields on real Windows. Global shortcut
registration may fail due to conflicts with other applications or IME and
must report its cause rather than silently pretending to capture.

## Host regression checks

Run `scripts/check-language-policy.sh` (30 checks),
`scripts/check-dictation-draft.sh` (11 draft scenarios and 7 clear/selection checks),
`scripts/check-incremental-dictation.sh` (long-text, pause/resume and segment-finalization scenarios),
`scripts/check-live-timing.sh` (duration policy and no timed session rollover),
`scripts/check-live-queue.sh` (200,000 FIFO-order checks and PCM batch boundaries),
`scripts/check-update-rules.sh` (GitHub release metadata policy),
`scripts/check-voice-panel-ui.sh` (control order, focus dismissal, stable meter and selection deletion),
`scripts/check-main-ui.sh` (two-column main actions and safe transcript clear),
`scripts/check-screen-awake.sh` (visible capture and sleep policy),
`scripts/check-voice-pause.sh` (simulated microphone pause/resume, muted capture,
Activity-to-IME handoff, queued text, stop and native cleanup),
`scripts/check-audio-sharing.sh` (Android audio capture policy hooks),
and `scripts/check-layout.sh`. All Java sources were also compiled with the
official Android API 34 SDK and the resources/manifest linked using AAPT2.
This verifies Java/API and resource linkage, not device runtime behavior.

## Native speech verification

The vendored Rust engine was built for x86_64-unknown-linux-gnu with
`--release --features c-api` and tested using `docs/tools/livetest.c` with
100 ms PCM chunks, in addition to the upstream tests documented in
[LIVE_VERIFICATION.md](LIVE_VERIFICATION.md).

Audio fixtures, downloaded only for local testing (not redistributed):

- Russian, 7.08 s: https://huggingface.co/spaces/k2-fsa/automatic-speech-recognition/resolve/main/test_wavs/russian/test.wav
- English, 7.90 s: https://raw.githubusercontent.com/k2-fsa/sherpa/0643dfb4e1e9851bccf766bfd23d335283c6b6f4/docs/source/_static/onnx/riscv64/a-test.wav

Models: `en-ru-uk.tzf.gz` and `silero_vad.onnx.gz` from the exact
`e034289132667fa8e87dd8d474a4dc59d447b2dc` engine revision, and the
`en.tzf` asset of ampl0/tinyasr v2.1 (TZF2, SHA-256 matches
[MODELS.md](MODELS.md)).

All runs used `langs=en,ru`:

| Model | Input | Start language | Native result | Final language |
|---|---|---|---|---|
| Pinned upstream TZF3 | Russian | ru | text produced | ru |
| Pinned upstream TZF3 | English | en | text produced | en |
| Pinned upstream TZF3 | Russian | default (en) | text produced | ru |
| Pinned upstream TZF3 | English | default (en) | text produced | en |
| v2.1 Telegram TZF2 | Russian | default (en) | text produced | ru |
| v2.1 Telegram TZF2 | English | default (en) | text produced | ru (misclassified) |

This establishes that Russian streaming works on these audio fixtures and
that excluding Ukrainian does not disable Russian or English. It does not
establish recognition accuracy or live microphone reliability on a phone.
The older model's auto-detect can choose the wrong enabled language; the newer
pinned TZF3 model is preferable for testing automatic bilingual dictation.

## Device acceptance checklist (not yet run)

- Install a build on ARM64 Android, grant microphone access, select
  `en-ru-uk.tzf` (or `en.tzf`). In Recognition languages choose English and
  Russian explicitly, not Auto. Ukrainian must be unchecked.
- Speak a Russian sentence for several seconds, Stop, confirm partial and
  final text. Repeat in English. Inspect Copy log: `langs=en,ru`.
- Select Auto and confirm it clears explicit choices and uses all languages
  of the model. Select the subset again and confirm Auto becomes unchecked.
- Repeat with Russian and English pinned separately. Stop immediately after
  starting, repeat start/stop, and switch apps while recording.
- Enable the auxiliary voice input method from the IME picker. Check the three
  buttons, partial replacements, final insertion, language name on Stop,
  clearing the whole editor during active recording, and subsequent words not
  reappearing from before Clear. Check Cancel after a finalized phrase.
- Enable the non-auxiliary voice-only IME as the default input method. Verify
  no letter keys are shown, dictation starts when focused, Stop finalizes
  without leaving the IME, and Cancel switches to the previous IME.
- Record continuously for longer than 60 seconds, crossing the former
  45-second boundary. Verify there is no timed native-session restart, no
  duplicated text, continued capture after Clear, and stable queue diagnostics.
  Stop while speech is still arriving and verify the last partial sentence is
  drained and committed exactly once.
  Repeat in Russian and English and while switching target applications.
- Check protected/password fields do not activate microphone dictation and
  that unsupported editor actions do not delete arbitrary text.
- On a custom ROM, confirm microphone source and chunk counters in Copy log;
  if it is still empty, collect the model, Android/ROM version and log.

## Long-running live capture

Live capture has no fixed recording-duration limit. The microphone continues to
feed the incremental TinyASR stream while older recognized words are committed
and old PCM is trimmed. The live full-context correction window is bounded to
six seconds; a short multilingual probe is used for initial language selection
and later language changes are reconsidered after a longer pause or a bounded periodic probe during uninterrupted speech. Sentence and
Stop finalization use the stream's committed/partial words rather than
re-encoding the entire recording.

The end-of-turn head reads the rolling encoder tail and current decoder state;
it does not run a second full encoder pass over the entire turn. The encoder
and decoder caches are bounded. Rust capture uses an ordered FIFO; one dispatcher
coalesces 80 ms reads into 320 ms model windows and applies backpressure to the
bounded core queue (128 batches, about 40.96 seconds of core-queue backlog).
The capture-ingress FIFO high-water mark is recorded. Normal Pause/Stop are barriers after
all previously accepted PCM; emergency Stop is the only preemptive path.

The offline file transcriber retains its separate full-context window and is
not subject to the live-session window.
