# Iris Live — Rust workspace

The repository is `KobaProduction/IrisLiveSTT` (rename verified).
All publisher and installation directory labels use **Koba Production**.
The working copy was moved without recloning to the canonical Server path
`/workspace/projects/irislivestt`. Local uncommitted work and the existing
branch were preserved; no commit or push was performed.

**Shipped product targets: Windows x64 and Android ARM64.** Linux also has an
independent local GUI/testing adapter, `iris-live-stt-linux`, with the same
Rust domain/application/core, deterministic PCM injection, real tinyasr
and headless visual captures. It is not yet a distributed Linux package.
See [Linux developer workflow](../docs/linux-development.md).
The entire product follows mandatory [Clean Architecture](../docs/architecture.md)
with architecture-dependent crates separated into these owners:

| Crate | Status and responsibility |
| --- | --- |
| `iris-live-stt-domain` | Pure typed language selection, transcripts, release identity and exclusive session ownership. |
| `iris-live-stt-application` | Typed use cases, commands and ports for speech and settings; no OS/UI imports. |
| `iris-live-stt-infrastructure` | Real tinyasr Rust model thread, 16kHz mono streaming resampler, transactional `redb` settings and safe model-folder access. |
| `iris-live-stt-client-core` | Bounded priority command queue, one serialized application worker, cached revisions and notifier callbacks. |
| `iris-live-stt-presentation` | Shared localized RU/EN screen state, platform-neutral controller. |
| `iris-live-stt-client-ui` | Adaptive egui 0.37 UI for mobile/tablet/desktop, derived from Blazer's common UI/controller pattern. |
| `iris-live-stt-windows` | Windows-only eframe/Glow and WASAPI/CPAL: native MSVC build, GUI smoke and microphone-to-ASR hardware tests passed; spoken dictation accuracy pending. |
| `iris-live-stt-linux` | Linux developer eframe/Glow GUI, PulseAudio/PipeWire or PCM fixture input, model import, and reproducible headless audio/UI probes. |
| `iris-live-stt-android` | Rust Android core/JNI, native egui EGR2 renderer, touch/IME packet transport, with an opt-in Java `rustPreview` Activity. The original shipped IME remains unchanged. |
| `iris-live-stt-quality` | Briareus **V1** `syn` structural complexity and dependency-direction gates. |
| `iris-live-stt-release` | Stable `vX.Y.N` and rolling Nightly `X.Y.N` update-manifest identity. |

## Local checks

```sh
bash scripts/verify-rust.sh        # first-party rustfmt, strict Clippy, tests, AST and JNI ABI checks
bash scripts/verify-local.sh       # also existing Android host/source tests
```

The style gate uses Briareus V1 production AST score **20** and test score
**35**, with a project-specific Clippy `cognitive_complexity` threshold **20**.
The format checker lists first-party packages explicitly: it must **never**
reformat the vendored `third_party/tinyasr` source tree.

## Local Windows build

From PowerShell on Windows with Rust 1.95 and the MSVC Rust target/toolchain:

```powershell
powershell -NoProfile -File scripts/build-windows.ps1
```

This produces a native eframe application, not an installer or published
artifact. Model files and the transactional settings DB live in the active
channel's `%LOCALAPPDATA%\Koba Production\Iris Live[ Nightly]` directory.
The channel is determined by validated on-disk installation metadata.

A packaged Stable/Nightly Windows Setup is now designed to embed the pinned
`en-ru-uk.tzf` and `silero_vad.onnx` packs in the read-only installation
directory. The one pinned `scripts/pinned-models.json` catalogue governs
SHA-256 and length checks in model staging, user-mode installation and NSIS
packaging; `scripts/check-model-pin-contract.sh` rejects drift. The Windows application reads those defaults when the user's
per-channel `%LOCALAPPDATA%` models directory has no same-named pack;
user-imported models take precedence and are never modified by Setup.
This is validated by host Rust tests and a mocked NSIS package build, **not**
by installation of the current Setup on Windows.

For development builds without a packaged Setup, run the staging step once
on a configured Windows checkout and optionally copy those models into
Stable and/or Nightly user directories:

```powershell
powershell -NoProfile -File scripts/stage-android-models.ps1
powershell -NoProfile -File scripts/install-windows-models.ps1 -Channel stable
powershell -NoProfile -File scripts/install-windows-models.ps1 -Channel nightly
```

The staging step fetches upstream tinyasr at an exact commit and validates
**TZF3** model SHA-256 digests, independently of historical Telegram TZF2
files. The installer refuses mismatched files and atomically stages verified
`en-ru-uk.tzf`, `en-fa.tzf` and `silero_vad.onnx` without overwriting
existing user models. When no explicit model preference exists, the verified
EN/RU/UK model is auto-selected and its actual languages are read through
Rust tinyasr; failure leaves the UI open with a visible error.

The native GUI displays the default Windows microphone name and a level meter
when the meter setting is enabled. WASAPI/CPAL capture converts interleaved
input to 16kHz mono on a bounded queue without storing microphone recordings.
On KOBA-LAPTOP the real default device delivered samples in a non-recording
hardware test, the pinned TZF3/Silero decoder accepted a silent PCM frame,
and an explicit **end-to-end WASAPI -> 16kHz resampling -> Rust ASR worker**
integration test passed with the real microphone. No audio was written to disk.
This does **not** prove spoken-word accuracy or all UI interactions during
long-duration dictation.
The Windows file picker exists as a prototype. Cross-platform release
identities, an opt-in bounded GitHub transport and a verified on-demand
Windows update use case are implemented and covered by host Rust tests.
The Windows Settings screen now invokes that use case on demand: it checks the
installed channel, downloads the verified Setup in a background worker, and
requests Windows UAC before launching silent in-place installation. The existing
process closes only when the NSIS maintenance operation begins. Real end-user
acceptance (network failures, UAC, rollback and restart) is still required.

## Windows voice keyboard candidate (not yet device accepted)

The native Windows-only platform adapters now define a prototype global
**Ctrl+Alt+Space** start/finish hotkey and separate **Ctrl+Alt+P**
pause/resume hotkey. Iris captures the external editor at Start and keeps its
compact nonactivating OSD visible through microphone shutdown, ordered PCM
drain, ASR finalization and last editor-text delivery. The OSD never shows
ASR text or `REC`; it keeps a compact meter with Pause and Stop controls. Windows UI Automation runs in its own
thread rather than blocking egui. Where the external editor supports a safe
TextPattern caret/selection, provisional ASR text is inserted directly into
that editor and revised there, with an exact owned-suffix check before each
replacement. Other editors receive only final text; focus/caret changes
abort replacement rather than risking deletion of unrelated content.
Pressing the global shortcut outside an editable field is a normal no-op.
The OSD now anchors near the bottom of the monitor, adapts to screen width and
shows elapsed speech duration, finalized word count, editable model language
chips, model busy/finalizing state and local editor-delivery timing. Failed
editor validation pauses the session without dismissing the OSD; Resume lets the user reattach a supported
field. UIA updates send only the changed draft suffix. Unchanged silent PCM
no longer publishes full GUI snapshots; dropped chunks are counted locally.
WASAPI capture now uses a causal anti-aliasing filter on rate reduction, 80 ms
16 kHz PCM packets, Peak/RMS/clipping diagnostics, native device format
metadata and a bounded multi-core native model executor (up to 4 workers).
These source/synthetic-audio checks are not a spoken-word accuracy benchmark.
External-editor dictation is not mirrored in the main application's result.
The toolbar contains neither a Clear Field action nor a settings panel. The
main Settings screen has a persistable CPAL microphone selector; the Models
screen has a safe native `.tzf`/Silero VAD import dialog. The updates section
now performs a verified GitHub release check and downloads
only the installed channel's Windows Setup. Both download and UAC launch are
explicit user actions; GitHub Releases also opens through the Windows shell.

These remain **source changes pending native Windows build and UI acceptance**.
UI Automation-provided `IsPassword` is used to reject password fields; browser
provider correctness and elevated/UIPI restrictions need separate Windows
acceptance. The project keeps its strict `unsafe_code = "forbid"` rule; only
reviewed dependency crates contain the Win32 calls.

## Android Rust preview — isolated from the installed app

The same opt-in ARM64 Rust library can now also be built on a Windows machine
with Rust 1.95, Android SDK and NDK 27.0 installed (no signing or deployment):

```powershell
powershell -NoProfile -File scripts/build-android-rust.ps1
```

The Windows build script selects the verified NDK ARM64 API-23 linker and
stages `libiris_live_stt_android.so` under the same ignored JNI directory.
This only proves ARM64 cross-compilation; the preview APK and device remain
separate acceptance gates.


The new Android renderer is an opt-in **`rustPreview` build type**, separate from
standard `coreDebug/fullDebug` and signed release builds. It includes a GLES2
EGR2 renderer, touch and text input dispatch, a Rust JNI core and a thin
`AudioRecord` adapter. Its JNI converter accepts 16kHz mono PCM16LE directly.
The Java surface and renderer are based on Blazer's MIT-licensed source; see
[`BLAZER_MIT_LICENSE.txt`](src/platform/android/BLAZER_MIT_LICENSE.txt).

From a configured Android NDK/SDK Linux build environment with
`aarch64-linux-android` Rust standard library installed:

```sh
bash scripts/build-android-rust.sh
# Stage the native .so under ignored rust/target/android-jnilibs/arm64-v8a
# For a Full flavor, first stage pinned model packs locally (Windows):
# powershell -NoProfile -File scripts/stage-android-models.ps1
# Then build a distinct, debug-signed APK with the Rust GUI enabled:
gradle assembleCoreRustPreview --no-daemon
# Or gradle assembleFullRustPreview --no-daemon (with bundled model assets).
```

The `rustPreview` build has a separate `.debug.rustpreview` application ID,
so it cannot overwrite an existing signed Stable application. Its manifest
advertises a separate Rust Activity for side-by-side comparison, and the
original Java IME remains available. The startup path installs bundled model
files on a worker thread and reads the **same `filesDir/tinyasr` directory** as
`ModelStore`. No duplicated model files or destructive migration is required.
Android screens request `FLAG_KEEP_SCREEN_ON` while recording and release
microphone ownership on Activity stop; screen-recorder conflicts remain subject
to the Android capture-priority policy.

The host quality gate compiles Rust JNI exports and runs egui EGR2 rendering,
texture replay, synthetic touch and PCM16-conversion tests. On KOBA-LAPTOP,
the ARM64 Rust JNI library and Android `assembleCoreDebug` and
`assembleCoreRustPreview` APKs were also compiled. Android build-tools confirmed
the debug APK signatures, the Rust JNI entry and the single Rust Preview
launcher. This demonstrates source/APK build acceptance, **not** device GPU,
touch, microphone, system IME, accessibility or update acceptance.

Do not replace the default launcher or enable signed release packaging of the
Rust preview until the full device path (fonts, touch, app model provisioning,
permission UX, long-running mic capture and IME) has been accepted.

Neither script publishes, signs, deploys or mutates a Git repository.

## Windows installation and update groundwork

The installed Blazer 0.2 Nightly on KOBA-LAPTOP uses a Windows installer,
`blazer-installation.json` and `blazer-owned-files.json` recording release
identity and SHA-256 of installed files. Iris Live now has its own source
implementation following this pattern:

- `rust/tools/windows-installer`: Rust installation metadata, file ownership,
  a journal-backed transaction and deterministic recovery from failed
  upgrades, plus channel-specific `windows-update-manifest.json` and
  checked GitHub release/manifest identity. Its opt-in check/download
  use case accepts a transport port and has fake-provider tests.
- `installer/windows/iris-live-stt.nsi`: local-only NSIS front end with
  embedded `IrisMaintenance.exe`, verified executable and pinned offline
  language/VAD model payloads, separate Stable/Nightly install directories
  and preservation of `%LOCALAPPDATA%` models/settings. It requests recovery
  if the registry/uninstaller stage fails.
- `scripts/package-windows.ps1`: local Windows/MSVC/NSIS packaging workflow.

Example command **on a configured Windows build machine** after
`scripts/build-windows.ps1` (no publication):

```powershell
powershell -NoProfile -File scripts/package-windows.ps1 -Channel nightly `
    -Version 0.1.1 -Sequence 1 -Revision 1 -Commit 0000000000000000000000000000000000000000 `
    -NsisPath "C:\Development\NSIS\3.13\makensis.exe" -LocalFixture
```

The SHA in this **explicit test fixture** is synthetic and cannot be
published; a normal installer requires an exact clean Git HEAD and matching
source commit. Current Rust tests and native Windows packaging confirm metadata generation,
channel/downgrade policy, installer construction and hash verification. The
local Windows build accepts explicit `-NsisPath` for NSIS discovery and an
explicit `-LocalFixture` mode for all-zero synthetic commit identity; normal
packaging rejects dirty source trees and mismatched Git HEADs. Local fixtures
are not publishable releases. The previous NSIS source was compiled on KOBA-LAPTOP, but the **new**
transaction-aware NSIS source has so far only been syntax-compiled using
mock executables on Linux with NSIS 3.08. Its Rust maintenance CLI passed
isolated fault-injection tests and bundled-model inventory checks; no new
native Windows installation or update has been performed. The source now has an opt-in network transport
and validated release check/download composition now invoked from the Windows
Settings GUI. An explicit Install button launches the verified NSIS Setup with
UAC and `/S /UPDATE`; Authenticode signing is not implemented. No automatic
update polling has been introduced.
