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
  shared engine thread. PCM is copied into a bounded queue, Stop drains queued
  chunks, pushes 400 ms of silence, finishes and frees the session. A second
  live client is rejected while another is active. Capture failures and queue
  overflow are logged.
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

## Follow-up input controls

- Auto/Manual is a radio selection; the language checklist is disabled and
  cleared in Auto. A Manual choice must include at least one model language.
- The auxiliary voice panel has no transcript preview. Stop commits, Cancel
  removes the composing draft and returns to the previous IME, and Clear
  cancels the session and requests clearing the entire active text field.
- Stop & send is enabled only for an editor exposing standard IME_ACTION_SEND.
  It is dispatched after a successful final commit. A failed send preserves
  text. There is no accessibility-based or synthetic click fallback.
- The separately registered Koba Speech keyboard is a basic non-auxiliary
  text IME with English/Russian, symbols, shift, space, backspace and editor
  actions. It starts listening only when requested and stays active after Stop.
  It shares the same recognition controller and language setting. Its Switch /
  Cancel control returns to another keyboard. It is not device-accepted yet.

## Host regression checks

Run `scripts/check-language-policy.sh` (30 checks),
`scripts/check-dictation-draft.sh` (11 draft scenarios and 9 editor-action checks), and
`scripts/check-layout.sh`. All Java sources were also compiled with the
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
- Enable the auxiliary voice keyboard; invoke it from HeliBoard or the system
  IME switcher. Check immediate in-field text, revision without duplication,
  final insertion, return, cancellation, focus change, and password fields.
  Check Stop & send in a field that exposes IME_ACTION_SEND, and verify
  it stays disabled elsewhere. Check Clear with text both before and after the
  cursor; verify unsupported editors are not modified. Check RecognitionService
  with a standard API client.
- Enable the non-auxiliary Koba Speech keyboard as the default input method.
  Type English/Russian, numbers and symbols; verify no auto-start of recording
  on activation, voice insertion, Stop remaining in the keyboard, return to
  previous IME, and normal text entry in password fields without microphone.
- On a custom ROM, confirm microphone source and chunk counters in Copy log;
  if it is still empty, collect the model, Android/ROM version and log.
