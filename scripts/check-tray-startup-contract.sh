#!/usr/bin/env bash
# Focused source contract: GUI subsystem, user-session tray and logon task.
set -euo pipefail
cd "$(dirname "$0")/.."
for pair in \
  'rust/src/platform/windows/main.rs|windows_subsystem = "windows"' \
  'rust/src/platform/windows/main.rs|--background' \
  'rust/src/platform/windows/desktop.rs|ViewportCommand::CancelClose' \
  'rust/src/platform/windows/desktop.rs|ViewportCommand::Visible(false)' \
  'rust/src/platform/windows/desktop.rs|check_maintenance_shutdown' \
  'rust/src/platform/windows/desktop.rs|RequestPaintWhileHidden' \
  'rust/src/platform/windows/tray.rs|TrayIconBuilder' \
  'rust/src/platform/windows/tray.rs|TrayIconEvent' \
  'rust/src/platform/windows/tray.rs|Action::Exit' \
  'installer/windows/iris-live-stt.nsi|Page custom SetupOptionsPage SetupOptionsLeave' \
  'installer/windows/iris-live-stt.nsi|StartupSelected' \
  'installer/windows/iris-live-stt.nsi|LaunchSelected' \
  'installer/windows/iris-live-stt.nsi|-Operation Snapshot' \
  'installer/windows/iris-live-stt.nsi|-Operation Apply' \
  'installer/windows/iris-live-stt.nsi|-Operation Restore' \
  'installer/windows/iris-live-stt.nsi|-Operation Remove' \
  'installer/windows/iris-live-stt.nsi|-Operation Launch' \
  'installer/windows/autostart.ps1|S-1-5-32-545' \
  'installer/windows/autostart.ps1|LeastPrivilege' \
  'installer/windows/autostart.ps1|--background' \
  'installer/windows/close-iris.ps1|.iris-maintenance-close' \
  'installer/windows/test-setup-native.ps1|not a GUI subsystem executable'; do
  file=${pair%%|*}
  pattern=${pair#*|}
  if ! grep -Fq -- "$pattern" "$file"; then
    echo "Missing desktop/tray/installer contract: $file => $pattern" >&2
    exit 1
  fi
done
if grep -Eq 'Stop-Process|taskkill|TerminateProcess' installer/windows/close-iris.ps1; then
  echo 'Maintenance must not kill arbitrary user processes' >&2
  exit 1
fi
echo 'Windows GUI/tray startup, installer options and exact maintenance shutdown wired'
