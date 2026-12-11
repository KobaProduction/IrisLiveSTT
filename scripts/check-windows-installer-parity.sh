#!/usr/bin/env bash
# Native Windows installer contract: no PowerShell during install/uninstall.
set -euo pipefail
cd "$(dirname "$0")/.."
setup=installer/windows/iris-live-stt.nsi
native=rust/tools/windows-installer/src/native.rs
smoke=installer/windows/test-setup-native.ps1
if [[ $(od -An -tx1 -N3 "$setup" | tr -d '[:space:]') != efbbbf ]]; then
  echo 'NSIS UI requires a UTF-8 BOM' >&2
  exit 1
fi
grep -Fq "'-INPUTCHARSET', 'UTF8'" scripts/package-windows.ps1
grep -Fq -- '-OUTPUTCHARSET UTF8 -PPO' scripts/package-windows.ps1
grep -Fq 'Автозапуск Iris Live в трее' "$setup"
for fragment in \
  '!insertmacro MUI_PAGE_WELCOME' \
  '!insertmacro MUI_PAGE_LICENSE' \
  '!insertmacro MUI_PAGE_DIRECTORY' \
  '!insertmacro MUI_PAGE_INSTFILES' \
  '!insertmacro MUI_PAGE_FINISH' \
  'InstallDirRegKey HKLM "${PRODUCT_REG}" "InstallLocation"' \
  'Function DirectoryChosen' \
  'Function un.onInit' \
  '!insertmacro CloseOwnedIris' \
  'SetShellVarContext all' \
  'StrCpy $ExistingInstallDir "$R0"' \
  'WriteRegStr HKLM "${PRODUCT_REG}" "InstallLocation" "$INSTDIR"' \
  'WriteRegStr HKLM "${STARTUP_REG}" "${STARTUP_NAME}"' \
  'DeleteRegValue HKLM "${STARTUP_REG}" "${STARTUP_NAME}"' \
  'IrisMaintenance.exe" close "$INSTDIR"'; do
  grep -Fq "$fragment" "$setup" || {
    echo "Missing Windows installer behavior: $fragment" >&2
    exit 1
  }
done
# No interpreter or script shipped into the elevated install/uninstall path.
if grep -Eiq 'powershell|\.ps1|STARTUP_HELPER|CLOSE_HELPER' "$setup"; then
  echo 'Install/uninstall still depends on PowerShell' >&2
  exit 1
fi
for fragment in 'CreateToolhelp32Snapshot' 'ProcessIdToSessionId' \
  'QueryFullProcessImageNameW' 'WaitForSingleObject' \
  'IrisLive.Close.v1'; do
  grep -Fq "$fragment" "$native"
done
if grep -Eq 'TerminateProcess|taskkill|Stop-Process' "$native"; then
  echo 'Maintenance must not terminate unrelated processes' >&2
  exit 1
fi
if sed -n '/^Function un.onInit$/,/^FunctionEnd$/p' "$setup" |
  grep -Eq 'StrCpy[[:space:]]+\$INSTDIR'; then
  echo 'Uninstall must preserve the installed directory' >&2
  exit 1
fi
grep -Fq 'User Selected Folder' "$smoke"
grep -Fq 'test-setup-native.ps1' .github/workflows/releases.yml
echo 'Windows installer: native close, HKLM Run autostart, user-selected folder, and no PowerShell'
