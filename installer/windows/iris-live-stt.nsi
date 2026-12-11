; Iris Live STT Windows Setup: NSIS UI with Rust-owned transactional file updates.
; A failed or interrupted installation leaves the previous verified image
; recoverable; no service, keylogging or user-data directory is touched.
Unicode true
ManifestDPIAware true
!include "MUI2.nsh"
!include "x64.nsh"
!include "WinVer.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "nsDialogs.nsh"

!ifndef STAGE
!error "Pass -DSTAGE=<staged absolute Windows path>"
!endif
!ifndef CHANNEL
!error "Pass -DCHANNEL=stable or nightly"
!endif
!ifndef VERSION
!error "Pass -DVERSION=X.Y.Z"
!endif
!ifndef REVISION
!error "Pass -DREVISION=<nightly revision, 0 for stable>"
!endif
!ifndef SETUP_OUT
!error "Pass -DSETUP_OUT=<new exe filename>"
!endif
!ifndef CLOSE_HELPER
!error "Pass -DCLOSE_HELPER=<absolute path to close-iris.ps1>"
!endif
!ifndef STARTUP_HELPER
!error "Pass -DSTARTUP_HELPER=<absolute path to autostart.ps1>"
!endif

!if "${CHANNEL}" == "nightly"
!define PRODUCT_NAME "Iris Live STT Nightly"
!define INSTALL_SUBDIR "Iris Live STT Nightly"
!define UNINSTALL_KEY "KobaProduction.ASR.Windows.Nightly"
!define DISPLAY_VERSION "${VERSION}"
!else if "${CHANNEL}" == "stable"
!define PRODUCT_NAME "Iris Live STT"
!define INSTALL_SUBDIR "Iris Live STT"
!define UNINSTALL_KEY "KobaProduction.ASR.Windows.Stable"
!define DISPLAY_VERSION "${VERSION}"
!else
!error "Unrecognized release channel"
!endif

Name "${PRODUCT_NAME}"
OutFile "${SETUP_OUT}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "CompanyName" "Koba Production"
VIAddVersionKey "ProductName" "${PRODUCT_NAME}"
VIAddVersionKey "ProductVersion" "${DISPLAY_VERSION}"
VIAddVersionKey "FileDescription" "Iris Live STT Windows Setup"
VIAddVersionKey "FileVersion" "${VERSION}.0"
VIAddVersionKey "LegalCopyright" "Copyright (c) Koba Production"
InstallDir "$PROGRAMFILES64\Koba Production\${INSTALL_SUBDIR}"
RequestExecutionLevel admin
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUninstDetails show

!define PRODUCT_REG "Software\Microsoft\Windows\CurrentVersion\Uninstall\${UNINSTALL_KEY}"
; Prefer the actual registered folder for manual upgrades.
InstallDirRegKey HKLM "${PRODUCT_REG}" "InstallLocation"
Var ExistingInstallDir
Var SetupMutex
Var StartupSelected
Var LaunchSelected
Var StartupCheckbox
Var LaunchCheckbox
Var PreviousAutoStart
Var TaskChanged
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${STAGE}\LICENSE"
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE DirectoryChosen
!insertmacro MUI_PAGE_DIRECTORY
Page custom SetupOptionsPage SetupOptionsLeave
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Russian"

LangString ExistingDirectoryLocked ${LANG_ENGLISH} "This channel is already installed at $ExistingInstallDir. Choose that folder or uninstall it before changing the location."
LangString ExistingDirectoryLocked ${LANG_RUSSIAN} "Эта версия уже установлена в $ExistingInstallDir. Выберите ту же папку либо сначала удалите приложение."
LangString ShutdownFailed ${LANG_ENGLISH} "Could not close the installed Iris Live STT application. $R5 No program files were changed."
LangString ShutdownFailed ${LANG_RUSSIAN} "Не удалось закрыть Iris Live STT. $R5 Файлы программы не изменены."
LangString SetupAlreadyRunning ${LANG_ENGLISH} "Another Iris Live STT setup or uninstaller is already running."
LangString SetupAlreadyRunning ${LANG_RUSSIAN} "Установка или удаление Iris Live STT уже выполняется."
LangString SetupOptionsTitle ${LANG_ENGLISH} "Startup and first launch"
LangString SetupOptionsTitle ${LANG_RUSSIAN} "Автозапуск и первый запуск"
LangString SetupOptionsDescription ${LANG_ENGLISH} "Choose what Iris Live STT should do after installation."
LangString SetupOptionsDescription ${LANG_RUSSIAN} "Укажите, как запускать Iris Live STT после установки."
LangString StartupOption ${LANG_ENGLISH} "Start Iris Live STT in the tray when signing in to Windows"
LangString StartupOption ${LANG_RUSSIAN} "Автозапуск Iris Live STT в трее при входе в Windows"
LangString LaunchOption ${LANG_ENGLISH} "Launch Iris Live STT in the tray after installation"
LangString LaunchOption ${LANG_RUSSIAN} "Запустить Iris Live STT в трее после установки"
LangString LaunchWarning ${LANG_ENGLISH} "Installation succeeded, but Iris Live STT could not be started automatically. Open it from the Start menu."
LangString LaunchWarning ${LANG_RUSSIAN} "Установка завершена, но Iris Live STT не запустился автоматически. Откройте его из меню «Пуск»."
LangString WrongPlatform ${LANG_ENGLISH} "Iris Live STT requires Windows 10 x64 or newer."
LangString WrongPlatform ${LANG_RUSSIAN} "Для Iris Live STT нужна Windows 10 x64 или новее."
LangString InvalidUninstallLocation ${LANG_ENGLISH} "Uninstaller is not running from its registered installation directory. No files were removed."
LangString InvalidUninstallLocation ${LANG_RUSSIAN} "Программа удаления запущена не из зарегистрированной папки. Файлы не удалены."

; Both install and uninstall hold one channel-specific mutex for their lifetime.
!macro GuardSetupMutex
  System::Call 'kernel32::CreateMutexW(p0,i0,w"Global\KobaProduction.IrisLiveSTT.${CHANNEL}.Setup")p.r0 ?e'
  StrCpy $SetupMutex $0
  Pop $R4
  ${If} $SetupMutex == 0
    MessageBox MB_ICONSTOP "$(SetupAlreadyRunning)" /SD IDOK
    Abort
  ${EndIf}
  ${If} $R4 == 183
    MessageBox MB_ICONSTOP "$(SetupAlreadyRunning)" /SD IDOK
    Abort
  ${EndIf}
!macroend

; Blazer's process policy: match the full installed executable path and
; Windows logon session, request WM_CLOSE, and wait rather than killing it.
!macro CloseOwnedIris
  SetDetailsPrint none
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File "/oname=CloseIris.ps1" "${CLOSE_HELPER}"
  SetDetailsPrint both
  nsExec::ExecToStack '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\CloseIris.ps1" -InstallDirectory "$INSTDIR"'
  Pop $R4
  Pop $R5
  ${If} $R4 != "0"
    MessageBox MB_ICONSTOP "$(ShutdownFailed)" /SD IDOK
    Abort
  ${EndIf}
!macroend

Function SetupOptionsPage
  !insertmacro MUI_HEADER_TEXT "$(SetupOptionsTitle)" "$(SetupOptionsDescription)"
  nsDialogs::Create 1018
  Pop $R0
  ${If} $R0 == error
    Abort
  ${EndIf}
  ${NSD_CreateCheckbox} 0 12u 100% 17u "$(StartupOption)"
  Pop $StartupCheckbox
  ${NSD_SetState} $StartupCheckbox $StartupSelected
  ${NSD_CreateCheckbox} 0 41u 100% 17u "$(LaunchOption)"
  Pop $LaunchCheckbox
  ${NSD_SetState} $LaunchCheckbox $LaunchSelected
  nsDialogs::Show
FunctionEnd

Function SetupOptionsLeave
  ${NSD_GetState} $StartupCheckbox $StartupSelected
  ${NSD_GetState} $LaunchCheckbox $LaunchSelected
FunctionEnd

Function DirectoryChosen
  ; An update must not silently orphan the previously registered install.
  ${If} $ExistingInstallDir != ""
  ${AndIf} $INSTDIR != $ExistingInstallDir
    MessageBox MB_ICONSTOP "$(ExistingDirectoryLocked)" /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

Function .onInit
  SetRegView 64
  SetShellVarContext all
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_ICONSTOP "$(WrongPlatform)" /SD IDOK
    Abort
  ${EndIf}
  !insertmacro GuardSetupMutex
  StrCpy $StartupSelected ${BST_CHECKED}
  StrCpy $LaunchSelected ${BST_CHECKED}
  ${If} ${Silent}
    ; Unattended updates must not open the end-user desktop.
    StrCpy $LaunchSelected ${BST_UNCHECKED}
  ${EndIf}
  StrCpy $PreviousAutoStart ""
  ClearErrors
  ReadRegDWORD $R0 HKLM "${PRODUCT_REG}" "AutoStart"
  ${IfNot} ${Errors}
    StrCpy $StartupSelected $R0
    StrCpy $PreviousAutoStart $R0
  ${EndIf}
  StrCpy $TaskChanged 0
  ; Never replace the user's chosen installation directory with a default.
  StrCpy $ExistingInstallDir ""
  ReadRegStr $R0 HKLM "${PRODUCT_REG}" "InstallLocation"
  ${If} $R0 != ""
    IfFileExists "$R0\app-installation.json" 0 no_registered_install
      StrCpy $ExistingInstallDir "$R0"
      StrCpy $INSTDIR "$R0"
    no_registered_install:
  ${EndIf}
FunctionEnd

Function un.onInit
  SetRegView 64
  SetShellVarContext all
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_ICONSTOP "$(WrongPlatform)" /SD IDOK
    Abort
  ${EndIf}
  !insertmacro GuardSetupMutex
  ; NSIS supplies $INSTDIR from the original uninstaller location.
  ; Never overwrite it with Program Files (custom installations are valid).
  ReadRegStr $R0 HKLM "${PRODUCT_REG}" "InstallLocation"
  ${If} $R0 == ""
  ${OrIf} $INSTDIR != $R0
    MessageBox MB_ICONSTOP "$(InvalidUninstallLocation)" /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

Section "Install" MainSection
  SetRegView 64
  ; After the user confirmed the destination, close only this installed app.
  !insertmacro CloseOwnedIris
  DetailPrint "Installation destination: $INSTDIR"
  SetDetailsPrint none
  CreateDirectory "$PLUGINSDIR\iris-payload"
  SetOutPath "$PLUGINSDIR\iris-payload"
  File "${STAGE}\IrisLiveSTT.exe"
  File "${STAGE}\LICENSE"
  File "${STAGE}\THIRD_PARTY_NOTICES.md"
  SetOutPath "$PLUGINSDIR\iris-payload\models"
  File "${STAGE}\models\en-ru-uk.tzf"
  File "${STAGE}\models\silero_vad.onnx"
  SetOutPath "$PLUGINSDIR\iris-payload"
  File "${STAGE}\app-installation.json"
  File "${STAGE}\app-owned-files.json"
  SetOutPath "$PLUGINSDIR"
  File "/oname=IrisMaintenance.exe" "${STAGE}\IrisMaintenance.exe"
  SetDetailsPrint both
  DetailPrint "Installing Iris Live STT to: $INSTDIR"
  SetDetailsPrint none
  SetOutPath "$PLUGINSDIR"
  File "/oname=IrisAutostart.ps1" "${STARTUP_HELPER}"
  SetDetailsPrint both

  ; Never rename or delete another program just because it has the same name.
  ; The Rust owner rejects a running/locked executable and restores old files.
  ${GetParameters} $R0
  StrCpy $R1 "install"
  ClearErrors
  ${GetOptions} $R0 "/UPDATE" $R2
  ${IfNot} ${Errors}
    StrCpy $R1 "update"
  ${EndIf}

  ; Before replacing an owned product file, preserve the prior uninstaller.
  ClearErrors
  IfFileExists "$INSTDIR\uninstall.exe" 0 backup_done
    CopyFiles /SILENT "$INSTDIR\uninstall.exe" "$PLUGINSDIR\previous-uninstall.exe"
    IfErrors backup_failed
  backup_done:
  ReadRegStr $R8 HKLM "${PRODUCT_REG}" "DisplayVersion"
  ClearErrors

  ExecWait '"$PLUGINSDIR\IrisMaintenance.exe" install "$PLUGINSDIR\iris-payload" "$INSTDIR" "${CHANNEL}" "$R1"' $R4
  ${If} $R4 != 0
    Goto install_failed
  ${EndIf}

  ; The Rust journal remains pending until the entire NSIS operation is ready.
  ; The uninstaller and registry never become a reason to destroy user models.
  SetOutPath "$INSTDIR"
  ClearErrors
  WriteUninstaller "$INSTDIR\uninstall.exe"
  IfErrors rollback
  CreateDirectory "$SMPROGRAMS\Koba Production\${PRODUCT_NAME}"
  IfErrors rollback
  CreateShortCut "$SMPROGRAMS\Koba Production\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk" "$INSTDIR\IrisLiveSTT.exe"
  IfErrors rollback
  CreateShortCut "$SMPROGRAMS\Koba Production\${PRODUCT_NAME}\Uninstall.lnk" "$INSTDIR\uninstall.exe"
  IfErrors rollback

  WriteRegStr HKLM "${PRODUCT_REG}" "DisplayName" "${PRODUCT_NAME}"
  IfErrors rollback
  WriteRegStr HKLM "${PRODUCT_REG}" "Publisher" "Koba Production"
  IfErrors rollback
  WriteRegStr HKLM "${PRODUCT_REG}" "DisplayVersion" "${DISPLAY_VERSION}"
  IfErrors rollback
  WriteRegStr HKLM "${PRODUCT_REG}" "InstallLocation" "$INSTDIR"
  IfErrors rollback
  WriteRegStr HKLM "${PRODUCT_REG}" "UninstallString" '$\"$INSTDIR\uninstall.exe$\"'
  IfErrors rollback
  WriteRegStr HKLM "${PRODUCT_REG}" "QuietUninstallString" '$\"$INSTDIR\uninstall.exe$\" /S'
  IfErrors rollback
  WriteRegStr HKLM "${PRODUCT_REG}" "DisplayIcon" "$INSTDIR\IrisLiveSTT.exe"
  IfErrors rollback
  WriteRegStr HKLM "${PRODUCT_REG}" "URLInfoAbout" "https://github.com/KobaProduction/IrisLiveSTT"
  IfErrors rollback
  WriteRegDWORD HKLM "${PRODUCT_REG}" "NoModify" 1
  IfErrors rollback
  WriteRegDWORD HKLM "${PRODUCT_REG}" "NoRepair" 1
  IfErrors rollback

  ; Koba PC Manager style: a least-privileged Users-group logon task.
  ; The task starts --background in the signed-in user session, never UAC.
  ExecWait '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\IrisAutostart.ps1" -Operation Snapshot -Channel "${CHANNEL}" -InstallDirectory "$INSTDIR" -SnapshotPath "$PLUGINSDIR\previous-task.xml"' $R4
  ${If} $R4 != 0
    Goto rollback
  ${EndIf}
  StrCpy $TaskChanged 1
  ExecWait '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\IrisAutostart.ps1" -Operation Apply -Channel "${CHANNEL}" -InstallDirectory "$INSTDIR" -StartAtLogon $StartupSelected' $R4
  ${If} $R4 != 0
    Goto rollback
  ${EndIf}
  WriteRegDWORD HKLM "${PRODUCT_REG}" "AutoStart" $StartupSelected
  IfErrors rollback

  ExecWait '"$PLUGINSDIR\IrisMaintenance.exe" commit "$INSTDIR"' $R4
  ${If} $R4 != 0
    Goto rollback
  ${EndIf}
  DetailPrint "Iris Live STT verified installation committed."
  ${If} $LaunchSelected == ${BST_CHECKED}
    ; Task Scheduler starts the UI with a regular user token, not with UAC.
    ExecWait '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\IrisAutostart.ps1" -Operation Launch -Channel "${CHANNEL}" -InstallDirectory "$INSTDIR"' $R4
    ${If} $R4 != 0
      MessageBox MB_ICONEXCLAMATION "$(LaunchWarning)" /SD IDOK
    ${EndIf}
  ${EndIf}
  Goto install_done

  rollback:
    ${If} $TaskChanged == 1
      ExecWait '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\IrisAutostart.ps1" -Operation Restore -Channel "${CHANNEL}" -InstallDirectory "$INSTDIR" -SnapshotPath "$PLUGINSDIR\previous-task.xml"' $R4
    ${EndIf}
    ; Keep only the previous verified product image after any partial failure.
    ExecWait '"$PLUGINSDIR\IrisMaintenance.exe" recover "$INSTDIR"' $R5
    IfFileExists "$PLUGINSDIR\previous-uninstall.exe" restore_uninstaller cleanup_uninstaller
  restore_uninstaller:
    CopyFiles /SILENT "$PLUGINSDIR\previous-uninstall.exe" "$INSTDIR\uninstall.exe"
    Goto restore_registry
  cleanup_uninstaller:
    Delete "$INSTDIR\uninstall.exe"
  restore_registry:
    ${If} $R8 == ""
      Delete "$SMPROGRAMS\Koba Production\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk"
      Delete "$SMPROGRAMS\Koba Production\${PRODUCT_NAME}\Uninstall.lnk"
      RMDir "$SMPROGRAMS\Koba Production\${PRODUCT_NAME}"
      RMDir "$INSTDIR\models"
      DeleteRegKey HKLM "${PRODUCT_REG}"
    ${Else}
      WriteRegStr HKLM "${PRODUCT_REG}" "DisplayVersion" "$R8"
      ${If} $PreviousAutoStart != ""
        WriteRegDWORD HKLM "${PRODUCT_REG}" "AutoStart" $PreviousAutoStart
      ${EndIf}
    ${EndIf}
    ${If} $R5 != 0
      MessageBox MB_ICONSTOP "Iris Live STT setup failed. Automatic recovery also failed. Preserve the installation directory for repair." /SD IDOK
      Abort
    ${EndIf}
    Goto install_failed

  backup_failed:
    MessageBox MB_ICONSTOP "Could not back up the existing uninstaller. No application files were replaced." /SD IDOK
    Abort

  install_failed:
    MessageBox MB_ICONSTOP "Installation failed or the application is running. Close Iris Live STT and retry; existing user data was not deleted." /SD IDOK
    Abort

  install_done:
SectionEnd

Section "Uninstall"
  SetRegView 64
  ; A custom installation must be removed from its actual location.
  ; Close that installation's GUI and microphone worker before deleting EXE.
  !insertmacro CloseOwnedIris
  ; Verify owned files before deleting. Never delete an unrelated program.
  SetDetailsPrint none
  SetOutPath "$PLUGINSDIR"
  File "/oname=IrisMaintenance.exe" "${STAGE}\IrisMaintenance.exe"
  File "/oname=IrisAutostart.ps1" "${STARTUP_HELPER}"
  SetDetailsPrint both
  ExecWait '"$PLUGINSDIR\IrisMaintenance.exe" verify "$INSTDIR" "${CHANNEL}"' $R4
  ${If} $R4 != 0
    MessageBox MB_ICONSTOP "Installation verification failed. Files were preserved for repair." /SD IDOK
    Abort
  ${EndIf}
  ExecWait '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\IrisAutostart.ps1" -Operation Remove -Channel "${CHANNEL}" -InstallDirectory "$INSTDIR"' $R4
  ${If} $R4 != 0
    MessageBox MB_ICONSTOP "Could not remove the Iris Live STT login task." /SD IDOK
    Abort
  ${EndIf}
  ClearErrors
  Delete "$INSTDIR\IrisLiveSTT.exe"
  IfErrors uninstall_failed
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\THIRD_PARTY_NOTICES.md"
  Delete "$INSTDIR\models\en-ru-uk.tzf"
  Delete "$INSTDIR\models\silero_vad.onnx"
  RMDir "$INSTDIR\models"
  Delete "$INSTDIR\app-installation.json"
  Delete "$INSTDIR\app-owned-files.json"
  Delete "$INSTDIR\uninstall.exe"
  Delete "$SMPROGRAMS\Koba Production\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk"
  Delete "$SMPROGRAMS\Koba Production\${PRODUCT_NAME}\Uninstall.lnk"
  RMDir "$SMPROGRAMS\Koba Production\${PRODUCT_NAME}"
  RMDir "$INSTDIR"
  DeleteRegKey HKLM "${PRODUCT_REG}"
  ; Models, recordings and settings under %LOCALAPPDATA% always survive.
  Goto uninstall_done

  uninstall_failed:
    MessageBox MB_ICONSTOP "Iris Live STT is still running or locked. No other product files were removed." /SD IDOK
    Abort
  uninstall_done:
SectionEnd
