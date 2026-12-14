#!/usr/bin/env bash
# Windows GUI/OSD, hotkey, microphone and native installer contract.
set -euo pipefail
cd "$(dirname "$0")/.."
for pair in \
  'rust/src/platform/windows/main.rs|windows_subsystem = "windows"' \
  'rust/tools/windows-installer/src/main.rs|windows_subsystem = "windows"' \
  'rust/src/platform/windows/main.rs|--background' \
  'rust/src/platform/windows/main.rs|win_desktop_utils::is_elevated()' \
  'rust/src/platform/windows/desktop.rs|ViewportCommand::CancelClose' \
  'rust/src/platform/windows/desktop.rs|ViewportCommand::Visible(false)' \
  'rust/src/platform/windows/desktop.rs|.with_decorations(false)' \
  'rust/src/platform/windows/desktop.rs|window_chrome::caption' \
  'rust/src/platform/windows/desktop.rs|window_chrome::resize_edges' \
  'rust/src/platform/windows/window_chrome.rs|ViewportCommand::StartDrag' \
  'rust/src/platform/windows/window_chrome.rs|ViewportCommand::BeginResize' \
  'rust/src/platform/windows/window_chrome.rs|ViewportCommand::Minimized(true)' \
  'rust/src/platform/windows/window_chrome.rs|ViewportCommand::Maximized(!maximized)' \
  'rust/src/platform/windows/window_chrome.rs|ViewportCommand::Close' \
  'rust/src/platform/windows/desktop.rs|pending_start' \
  'rust/src/platform/windows/desktop.rs|pending_stop' \
  'rust/src/platform/windows/desktop.rs|process_palette_actions' \
  'rust/src/platform/windows/desktop.rs|reconcile_voice_session' \
  'rust/src/platform/windows/desktop.rs|self.show_palette(ui.ctx());' \
  'rust/src/platform/windows/dictation_panel.rs|show_viewport_deferred' \
  'rust/src/platform/windows/dictation_panel.rs|Action::Pause' \
  'rust/src/platform/windows/dictation_panel.rs|Action::Resume' \
  'rust/src/platform/windows/dictation_panel.rs|Action::Stop' \
  'rust/src/platform/windows/dictation_panel.rs|draw_levels' \
  'rust/src/platform/windows/input_writer.rs|EditorTarget::capture()' \
  'rust/src/platform/windows/input_writer.rs|cursor.plan' \
  'rust/src/platform/windows/input_writer.rs|fn coalesce(' \
  'rust/src/platform/windows/hotkey.rs|pub const TOGGLE_LABEL: &str = "Ctrl+Alt+Space";' \
  'rust/src/platform/windows/hotkey.rs|pub const PAUSE_LABEL: &str = "Ctrl+Alt+P";' \
  'rust/src/platform/windows/desktop.rs|finish_capture_boundary(Owner::VoiceKeyboard, false)' \
  'rust/src/platform/windows/desktop.rs|fn request_voice_finish(' \
  'rust/src/platform/windows/dictation_panel.rs|Action::SetLanguages(' \
  'rust/src/platform/windows/dictation_panel.rs|ModelStatus' \
  'rust/src/infrastructure/decoder.rs|pub struct DecoderActivity' \
  'rust/src/infrastructure/audio/lowpass.rs|pub(super) struct LowPass' \
  'rust/src/infrastructure/audio.rs|const OUTPUT_CHUNK: usize = 1_280' \
  'rust/src/client-core/queue.rs|barrier_after_queue' \
  'rust/src/platform/windows/voice_metrics.rs|pub struct VoiceTelemetry' \
  'rust/src/platform/windows/desktop.rs|self.voice_metrics.sample(' \
  'rust/src/platform/windows/dictation_panel.rs|position_for_monitor' \
  'rust/src/platform/windows/dictation_panel.rs|metrics.words' \
  'rust/src/presentation/client-ui/screens.rs|Key::InterfaceLanguage' \
  'rust/src/presentation/client-ui/screens.rs|Key::ModelLanguagesHint' \
  'rust/src/platform/windows/tray.rs|TrayIconBuilder' \
  'rust/src/platform/windows/tray.rs|Action::Exit' \
  'installer/windows/iris-live-stt.nsi|Page custom SetupOptionsPage SetupOptionsLeave' \
  'installer/windows/iris-live-stt.nsi|StartupSelected' \
  'installer/windows/iris-live-stt.nsi|LaunchSelected' \
  'installer/windows/iris-live-stt.nsi|WriteRegStr HKLM "${STARTUP_REG}"' \
  'installer/windows/iris-live-stt.nsi|DeleteRegValue HKLM "${STARTUP_REG}"' \
  'rust/tools/windows-installer/src/native.rs|IrisLive.Close.v1' \
  'installer/windows/test-setup-native.ps1|Unexpected console subsystem'; do
  file=${pair%%|*}
  pattern=${pair#*|}
  if ! grep -Fq -- "$pattern" "$file"; then
    echo "Missing Windows OSD/install contract: $file => $pattern" >&2
    exit 1
  fi
done
if grep -Eq 'transcript\.partial\(|● REC|fn status\(' rust/src/platform/windows/dictation_panel.rs; then
  echo 'Voice OSD must not display recognition text or REC state' >&2
  exit 1
fi
if grep -Fq 'Key::Languages' <(sed -n '/^pub fn settings(/,/^pub fn about(/p' rust/src/presentation/client-ui/screens.rs); then
  echo 'Settings must distinguish interface locale from recognition languages' >&2
  exit 1
fi
echo 'Windows bottom OSD, per-model languages, metrics, editor worker and native startup wired'
