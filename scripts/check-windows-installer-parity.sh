#!/usr/bin/env bash
# Focused guard for user-visible Windows installer mistakes found in v0.1.1.
set -euo pipefail
cd "$(dirname "$0")/.."
setup=installer/windows/iris-live-stt.nsi
close=installer/windows/close-iris.ps1
native=installer/windows/test-setup-native.ps1
# NSIS 3 on Windows interprets a BOM-less .nsi as ACP, corrupting Cyrillic.
# Require both a UTF-8 signature and an explicit compiler input charset.
if [[ $(od -An -tx1 -N3 "$setup" | tr -d '[:space:]') != efbbbf ]]; then
  echo 'NSIS source must begin with a UTF-8 BOM to preserve Russian UI' >&2
  exit 1
fi
grep -Fq "'-INPUTCHARSET', 'UTF8'" scripts/package-windows.ps1
grep -Fq -- '-OUTPUTCHARSET UTF8 -PPO' scripts/package-windows.ps1
grep -Fq 'Автозапуск Iris Live в трее' "$setup"
grep -Fq 'Запустить Iris Live в трее' "$setup"
for fragment in \
  '!insertmacro MUI_PAGE_WELCOME' \
  '!insertmacro MUI_PAGE_LICENSE' \
  '!insertmacro MUI_PAGE_DIRECTORY' \
  '!insertmacro MUI_PAGE_INSTFILES' \
  '!insertmacro MUI_PAGE_FINISH' \
  '!insertmacro MUI_UNPAGE_CONFIRM' \
  '!insertmacro MUI_UNPAGE_FINISH' \
  'InstallDirRegKey HKLM "${PRODUCT_REG}" "InstallLocation"' \
  'Function DirectoryChosen' \
  'Function un.onInit' \
  '!insertmacro CloseOwnedIris' \
  'SetShellVarContext all' \
  'StrCpy $ExistingInstallDir "$R0"' \
  'WriteRegStr HKLM "${PRODUCT_REG}" "InstallLocation" "$INSTDIR"'; do
  grep -Fq "$fragment" "$setup" || {
    echo "Missing Windows installer behavior: $fragment" >&2
    exit 1
  }
done
# This was the exact v0.1.1 uninstall regression.
if sed -n '/^Function un.onInit$/,/^FunctionEnd$/p' "$setup" |
  grep -Eq 'StrCpy[[:space:]]+\$INSTDIR'; then
  echo 'Windows uninstaller overwrites the registered installation directory' >&2
  exit 1
fi
for fragment in 'Get-CimInstance Win32_Process' 'GetProcessById' \
  'MainModule.FileName' 'CloseMainWindow()' 'WaitForExit(' \
  'SessionId' 'CreationDate'; do
  grep -Fq "$fragment" "$close" || {
    echo "Blazer-style process-ownership/close rule missing: $fragment" >&2
    exit 1
  }
done
if grep -Eq 'taskkill|Stop-Process|\.Kill\(|TerminateProcess' "$close"; then
  echo 'Installer must not kill an arbitrary Windows process' >&2
  exit 1
fi
grep -Fq 'User Selected Folder' "$native"
grep -Fq 'close-iris.ps1' scripts/package-windows.ps1
grep -Fq 'test-setup-native.ps1' .github/workflows/releases.yml
grep -Fq 'test-close-iris.ps1' .github/workflows/releases.yml
echo 'Windows installer: explicit destination, saved path, owned graceful close, native CI steps verified'
