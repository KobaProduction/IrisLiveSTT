# Iris Live — Clean Architecture and DDD

**Binding architectural rule:** dependencies point inward. This is the
mandatory project adaptation of
[AI Agent Workflow / Clean Architecture and DDD](https://github.com/ArthurKoba/ai-agent-workflow/blob/main/skills/software-engineering/clean-architecture-ddd.md).
Do not treat the VPN domain of [Blazer](https://github.com/KobaProduction/Blazer)
as reusable speech functionality: reuse its layering, typed state and UI
integration model instead.

## Layer owners

| Owner | Owns | Forbidden dependencies |
| --- | --- | --- |
| `rust/src/domain` | Audio session ownership, language selection, transcript/release value objects and invariants | OS, JNI, network, eframe/egui, Android, persistence |
| `rust/src/application` | Typed use cases, commands, results, ports for mic/ASR/storage/update; lifecycle orchestration | Concrete filesystem/HTTP/Android implementations, GUI |
| `rust/src/infrastructure` | ASR engine adapter, local persistence, network/update service, codecs | UI state, platform Activity |
| `rust/src/client-core` | One serialized session coordinator, bounded queues, cancellation and progress snapshots | Android UI, global app singleton |
| `rust/src/presentation/shared` | Screen state, typed localization and view-model adaptation | OS APIs, ASR implementation |
| `rust/src/presentation/client-ui` | Adaptive egui screens and widgets | Direct native microphone/IME, HTTP |
| `rust/src/platform/windows` | Windows eframe/Glow desktop, WASAPI capture, future installer/update adapter | Android SDK |
| `rust/src/platform/linux` | Linux developer-only eframe/Glow GUI, PulseAudio/PipeWire capture, reproducible PCM probe and software screenshots | Windows/Android OS APIs, ASR policy and model-handle ownership |
| `rust/src/platform/android` | Rust JNI core, egui/EGR2 renderer, thin Java Activity, Android `AudioRecord`/IME and permissions | Speech rules, Windows APIs |

The platform composition root wires implementations of application ports.
On Windows the composition root reads the installed `app-installation.json`
through the pure `iris-live-stt-windows-installer` metadata library; it
validates the installed release channel before choosing the Stable or Nightly
user-data directory. Neither metadata parsing nor channel identity is domain I/O.
The first concrete Rust layer owners are now in `rust/src` (not only a domain
placeholder). The common UI uses egui 0.37 as in Blazer, and the platform
executable/Android bridge depends on the same presentation/controller types.
Linux is now available as a **local development host**, using the same
runtime application and shared UI, while neither a signed Linux release nor
macOS/iOS products are included. Its optional synthetic PCM/preview renderer
and OS input adapters remain outside domain/application (see
[Linux development](linux-development.md)).
Don't create empty layers solely to match a diagram. Existing Java code is
*transition debt*, not the target architecture. A migration gate must move
real behavior behind a typed contract and verify it before deleting Java.

## Responsive application shell

The shared egui client owns responsive layout; Windows only sets native window
constraints. The main Windows window starts at 850 × 670 logical points and has
a minimum inner size of 440 × 380, consistent with the Koba PC Manager minimum.
At smaller effective viewport widths (including embedded UI previews or OS
snapping), the shared UI must remain readable without expanding the viewport.
The current Koba-inspired UI uses a compact navigation selector below 650
points (in the Windows caption, or the shared Android content), then a
166-point desktop sidebar; titles truncate on one line. Like Blazer, page
content scrolls independently with a reserved scrollbar gutter. The
root Windows window paints an opaque surface even when the renderer clear is
transparent to support the separate translucent OSD viewport.

Do **not** use stateful `egui::Grid` to size the responsive navigation: cached
column widths from a larger prior frame caused a 320-point window to expand to
380 points after resizing. Explicit rows must recompute their widths every
frame. `rust/src/presentation/client-ui/view.rs` tests shrinking/growing
viewports and all four pages at widths from 130 to 1200 points; these are source
layout checks, not a substitute for native Windows DPI/snap acceptance.

## Native presentation ownership

The shared egui client owns neutral Koba Production theme, page hierarchy,
layout breakpoints, scrollable content, compact navigation, and the same
control metrics on Windows and the Android Rust preview. The Windows platform
owns a frameless root caption/resize adapter; it uses safe egui viewport
commands (`StartDrag`, `BeginResize`, `Minimized`, `Maximized`, `Close`)
without Win32 unsafe subclassing or changing the resident tray lifecycle.
The separately owned voice OSD takes the same neutral palette without changing
ASR/editor contracts. Design tokens and acceptance are documented at
[interface.md](interface.md).

## Domain/application contracts

Model recognition language selections are per model: domain `Settings` owns
the invariant and active-model selection, infrastructure `RedbSettingsStore`
serializes the bounded map compatibly with existing schema-1 settings, and
shared presentation renders the active model's language checkboxes. Interface
locale is independent of model language restrictions. On Windows, the OS/UIA
input worker owns editor focus, caret validation and incremental replacement;
in-memory voice telemetry counts duration/words, editor-delivery timing and
dropped PCM without persistently capturing audio or text. The application
worker only publishes state revisions on meaningful changes, not identical
silent PCM frames.

The Windows `hotkey` adapter routes distinct global Start/Finalize and
Pause/Resume actions to application intents. `client-core` owns the bounded
queue: urgent emergency Stop discards queued PCM; the new ordered Finalize
accepts no further audio, drains already accepted packets, then invokes
native `finish`. The OSD waits for final editor delivery before disappearing.
Infrastructure owns native PCM normalization, anti-alias filtering, small
packet buffering and decoder activity telemetry; Windows and Linux platform
adapters own native capture/device selection and display diagnostics. Platform code never
owns the ASR model handle. Optional upstream model downloads are performed by
the infrastructure catalog/transport from an exact pinned tinyasr Git commit,
with streaming gzip decoding and SHA-256/size/container validation before
an atomic no-replace user-model install. The Windows UI starts that work only
on explicit user action in Models, with a background worker; About hosts
application updates. No network request is made just by opening Models.

The domain expresses a single owner of an ASR session. A backgrounded Activity
must release the microphone, and a queued IME session starts only after the
previous native worker acknowledges teardown. UI selection/cursor events do
not mean Stop. Pausing an IME releases its AudioRecord but preserves text.

The application owns transitions from `Command` to `Effect`/`Snapshot`, not
Android lifecycle callbacks. Use-cases return typed outcomes and progress,
without constructing platform adapters or launching processes. Android callbacks
adapt these transitions, and backend/storage/network adapters own the I/O.

## Non-negotiable external boundaries

- Android's `InputMethodService` and `InputConnection` remain necessary for
  focus, composing text and input in arbitrary host apps. An egui view alone
  cannot replace them. Password fields are never recorded.
- `AudioRecord` and native tinyasr model handles are released/consumed on their
  owning thread; do not introduce concurrency to "fix" serialization without
  proving the model is thread-safe.
- `FLAG_KEEP_SCREEN_ON` is scoped to a visible capture; screen-off background
  recording is a separate microphone foreground-service product decision.
- Updater verifies channel, version identity, commit, asset hashes, original
  Android signing certificate and monotonic versionCode. GitHub transport and
  Android PackageInstaller are infrastructure/platform adapters, never domain.
- Domain code uses only std; the native `syn` architecture/structural gate
  also checks Cargo dependencies for forbidden outward edges. No Python
  implementation is part of the new Rust workspace.

## Testing levels

`source reviewed → cargo fmt/clippy/AST/architecture → Rust tests → Android
build → emulator/runtime → physical-device acceptance`. Never infer the next
level from the previous one. Versioning and lint gates must be runnable locally
without triggering GitHub or publishing releases.

Task-specific phases: [Rust migration](RUST_MIGRATION.md),
[releases](releases.md), [local development](development.md).

## Long-running live capture

The live TinyASR session is stream-first and does not re-encode the complete
recording at each pause or at Stop. EOU is evaluated from the stream's rolling
encoder tail and current decoder state. Multilingual identification uses a
short bounded probe; later language rescans happen after a longer pause or a bounded periodic probe during uninterrupted speech. A
bounded correction window and periodic stream-word commits trim old PCM and
tokens while preserving the full committed transcript. Decoder context and
encoder-tail caches are bounded. Capture uses an ordered FIFO; one dispatcher
coalesces reads into 320 ms model windows and applies backpressure to the
bounded core command queue. Normal Pause/Finalize follow every accepted PCM
batch; emergency Stop remains the explicit preemptive path. Offline file
transcription remains a separate full-context path.
