# Koba Speech → Rust: migration contract

Status: **preparation, not yet a Rust Android application**. Checked against
[KobaProduction/Blazer](https://github.com/KobaProduction/Blazer) `main` on
2026-12-09, including its `AGENTS.md`, `README.md`, `Cargo.toml`,
`docs/frontend.md`, `src/platform/android/bridge.rs`,
`src/presentation/client-ui/view/theme.rs` and
`src/infrastructure/app_updates.rs`.

## Reference: what Blazer actually provides

Blazer is a Rust VPN product, not an ASR engine. Its reusable design is:

- `src/domain` → pure values and invariants; no OS/UI dependencies.
- `src/application` → use cases and ports; typed commands and results.
- `src/infrastructure` → persistence, HTTP and operating-system adapters.
- `src/client-core` → single authoritative session, serialized commands,
  cached state snapshots and change notifications to renderers.
- `src/presentation/shared` and `src/presentation/client-ui` → localized,
  adaptive egui screens and shared widgets; no duplicated platform UI.
- `src/platform/android` → Rust process bridge with a small Java/JNI host,
  Android services, rendering surface and platform-specific installer.

Blazer uses `egui/eframe` for Windows and a native renderer on Android. Its
mobile layout, theme and localization demonstrate patterns to study, **not**
Blazer product screens to copy verbatim. Existing VPN protocols and BlazeCore
must not be pulled into Koba Speech.

Blazer's updater has **two parts**: shared GitHub release/manifest identity and
hash verification in `src/infrastructure/app_updates.rs`, and Android-specific
`AndroidUpdates.java`, `UpdateFeed.java` and `UpdateInstaller.java`. The Android
host handles the system PackageInstaller confirmation. Reuse this separation,
not its Blazer package IDs, APK filenames or VPN release channels.

The Blazer application's Rust code is MIT. The current tinyasr engine and its
linked Android deliverables have GPL-3.0-or-later obligations. Verify license
compatibility and redistribution of sources before incorporating common code.

## Target Koba Speech package boundaries

| Layer | Planned ownership | Do not put here |
| --- | --- | --- |
| `rust/src/domain` | Session ownership and state invariants, recognition language set, transcript identity and revisions | JNI, Android context, egui, `AudioRecord` |
| `rust/src/application` | `Start`, `Pause`, `Resume`, `Clear`, `Stop`, model load, file/stream transcription, update-check orchestration; typed ports and progress snapshots | Android permissions and activity callbacks |
| `rust/src/infrastructure` | tinyasr Rust engine adapter, encrypted local settings, cancellable file/HTTP updates, release manifests | UI or Android view instances |
| `rust/src/client-core` | One serialized ASR engine owner, bounded commands, cancellation and pending handoff, monotonic snapshot revisions | Multiple concurrent accesses to a native model handle |
| `rust/src/presentation/shared` | English/Russian localizations and platform-neutral screen state | Android `InputConnection` |
| `rust/src/presentation/client-ui` | Adaptive egui application screens: packs, files, Live, results, updates | System IME and sideload permissions |
| `rust/src/platform/android` | Small `Activity`, `InputMethodService`, `RecognitionService`, `AudioRecord`, `MediaCodec`, JNI callback, clipboard, system installer, foreground-service constraints | ASR decoding or business policy |
| Future `rust/src/platform/windows` | Desktop entrypoint, audio adapter, file dialogs, signed updater | Android APIs |

**Important limitation:** Android *requires* platform entrypoints and a real
`InputMethodService`/`InputConnection` to type into other apps. “Thin Android”
means those interfaces and screen-awake/permission controls stay at the OS
boundary; putting egui in charge of IME text insertion would be incorrect.
The egui UI is the primary app interface, while a compact native Android IME
view can remain the accessibility-/editor-compatible adapter until a shared
custom renderer is verified on physical phones.

## Session / capture contract (before performance work)

- Exactly one owner holds the microphone/native ASR handle at a time:
  `ActivityLive`, `ActivityNote`, `VoiceKeyboard`, `RecognitionService`.
- A backgrounded Activity **releases** the microphone. The native worker must
  acknowledge session teardown before a queued IME session starts; merely
  unloading a model does not release an active mic and queueing a second
  native job behind an indefinitely running job never fixes contention.
- When the user leaves main Live, finalize and preserve already committed
  words locally. When leaving a WAV recording, close it and offer later
  transcription; never transcribe in the background without consent.
- A paused IME does not hold a microphone; Resume starts the next segment in
  the same editor. Stop/Close cancels pending requests and releases native
  state. The settings/cursor callbacks are not Stop events.
- `ModelStore` may cache one model, but must never expose its native handle
  across concurrent threads. No parallel tinyasr sessions until the engine's
  ownership and throughput constraints are re-evaluated. Parallel *workers*
  do not imply thread-safe use of a model handle.
- App Live can keep its own visible Activity screen awake during recording;
  the flag must be removed immediately on stop, background, permission loss or
  inactivity. The IME makes a scoped `View.setKeepScreenOn()` request while
  visible and listening; it **cannot promise** to keep an unrelated host
  Activity awake on every Android ROM. A screen-off/background microphone
  service is a separate, privacy-sensitive feature requiring explicit UX,
  notification and Android microphone foreground-service rules.
- Android may silence one of two simultaneous microphone recorders. No Rust
  rewrite changes this Android policy. A capture-policy callback must notify
  the user and discard muted data, with recovery when input is restored.

## First implementation slice now present

`rust/Cargo.toml` is an isolated Cargo workspace with `koba-speech-domain`.
It contains `SessionCoordinator` / `Snapshot` / typed `Command` and `Effect`
contracts with tests for Activity → IME handoff, only-one-pending-owner,
release acknowledgement, pause/resume and background teardown.

This crate **does not** replace any JNI/Android path yet. The shipped Android
code still uses `LiveRecognition` and its serialized `Engine` worker; the
current fix bridges the user-facing ownership gap there. The native Rust
coordinator must become authoritative in a later tested step, avoiding two
competing policy implementations in production.

Run without network or Android SDK:

```bash
cargo fmt --manifest-path rust/Cargo.toml --all -- --check
cargo test --manifest-path rust/Cargo.toml --locked --offline
cargo clippy --manifest-path rust/Cargo.toml --offline --all-targets -- -D warnings
```

## Next migration gates

1. **Typed core and JNI shadow adapter** — add application ports and a
   `ClientHandle`-style serialized worker. Mirror current Java events in
   tests, then switch one Android entrypoint at a time; don't break existing
   input routing or the screen wake policy.
2. **ASR engine ownership** — reuse the pinned tinyasr Rust crate and isolate
   any C-ABI / JNI `unsafe` in an auditable adapter. Match model loads,
   multicandidate language detection, interim events, long-session rollovers,
   silence and interruptions to the existing signed builds.
3. **Common UI** — port the main Activity to Blazer-style egui adaptive views
   with shared localized state. Retain the Android voice-only IME shell until
   cursor focus, accessibility, composition and keyboard switching pass device
   acceptance. Separate desktop window from Android editor integration.
4. **Updates and releases** — use typed update states and a verified release
   manifest, Android PackageInstaller with user confirmation and future
   platform-specific Windows installer. Preserve current APK `applicationId`
   (`dev.tinyasr.app`, `.core` flavor), **persistent Android signing key**
   `KOBA_SPEECH_ANDROID_SIGNING_KEY`, flavor selection and monotonically
   increasing `versionCode`, so existing users can update in place. Never
   regenerate the keystore during a migration.
5. **Desktop** — add a Windows recording adapter, file/clipboard APIs and
   offline model packaging, sharing the same session coordinator and UI state.
6. **Physical acceptance** — test Android lifecycle, 10+ min dictation, real
   host editor focus/cursor transitions, pause/resume, Android API recognition
   callers, screen idle, screen recorder microphone arbitration, large-font UI,
   updater install/rollback and memory/battery pressure. Run the independent
   desktop platform gate; a working Rust unit test alone proves none of these.

## Decisions deliberately not made yet

Do not migrate the entire application in one commit or fork Blazer into this
repository. No additional foreground microphone service has been authorized;
no periodic update checks are enabled. UI accent/corner geometry can be
re-evaluated after native Rust widgets have real Android screenshots. Focus
and active audio ownership should be fixed before introducing a second engine
process, parallel decoders or a desktop service.
