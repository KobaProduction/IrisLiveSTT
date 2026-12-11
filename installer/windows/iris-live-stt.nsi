; Iris Live Windows Setup: NSIS UI with Rust-owned transactional file updates.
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
!ifndef STDUTILS_ROOT
!error "Pass -DSTDUTILS_ROOT=<verified StdUtils build directory>"
!endif
; Include a digest-pinned native NSIS plug-in at compilation. This runs inside
; Setup and launches the GUI through Explorer's unelevated ShellDispatch COM.
!addincludedir "${STDUTILS_ROOT}\Include"
!addplugindir /x86-unicode "${STDUTILS_ROOT}\Plugins\Unicode"
!include "StdUtils.nsh"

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

!if "${CHANNEL}" == "nightly"
!define PRODUCT_NAME "Iris Live Nightly"
!define INSTALL_SUBDIR "Iris Live Nightly"
!define UNINSTALL_KEY "KobaProduction.IrisLive.Windows.Nightly"
!define DISPLAY_VERSION "${VERSION}"
!else if "${CHANNEL}" == "stable"
!define PRODUCT_NAME "Iris Live"
!define INSTALL_SUBDIR "Iris Live"
!define UNINSTALL_KEY "KobaProduction.IrisLive.Windows.Stable"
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
VIAddVersionKey "FileDescription" "Iris Live Windows Setup"
VIAddVersionKey "FileVersion" "${VERSION}.0"
VIAddVersionKey "LegalCopyright" "Copyright (c) Koba Production"
InstallDir "$PROGRAMFILES64\Koba Production\${INSTALL_SUBDIR}"
RequestExecutionLevel admin
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUninstDetails show

!define PRODUCT_REG "Software\Microsoft\Windows\CurrentVersion\Uninstall\${UNINSTALL_KEY}"
!define STARTUP_REG "Software\Microsoft\Windows\CurrentVersion\Run"
!define STARTUP_NAME "KobaProduction.IrisLive.${CHANNEL}"
; Prefer the actual registered folder for manual upgrades.
InstallDirRegKey HKLM "${PRODUCT_REG}" "InstallLocation"
Var ExistingInstallDir
Var SetupMutex
Var StartupSelected
Var LaunchSelected
Var StartupCheckbox
Var LaunchCheckbox
Var PreviousAutoStart
Var PreviousRun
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
LangString ShutdownFailed ${LANG_ENGLISH} "Could not close the installed Iris Live application. $R5 No program files were changed."
LangString ShutdownFailed ${LANG_RUSSIAN} "Не удалось закрыть Iris Live. $R5 Файлы программы не изменены."
LangString SetupAlreadyRunning ${LANG_ENGLISH} "Another Iris Live setup or uninstaller is already running."
LangString SetupAlreadyRunning ${LANG_RUSSIAN} "Установка или удаление Iris Live уже выполняется."
LangString SetupOptionsTitle ${LANG_ENGLISH} "Startup and first launch"
LangString SetupOptionsTitle ${LANG_RUSSIAN} "Автозапуск и первый запуск"
LangString SetupOptionsDescription ${LANG_ENGLISH} "Choose what Iris Live should do after installation."
LangString SetupOptionsDescription ${LANG_RUSSIAN} "Укажите, как запускать Iris Live после установки."
LangString StartupOption ${LANG_ENGLISH} "Start Iris Live in the tray when signing in to Windows"
LangString StartupOption ${LANG_RUSSIAN} "Автозапуск Iris Live в трее при входе в Windows"
LangString LaunchOption ${LANG_ENGLISH} "Launch Iris Live in the tray after installation"
LangString LaunchOption ${LANG_RUSSIAN} "Запустить Iris Live в трее после установки"
LangString LaunchWarning ${LANG_ENGLISH} "Installation succeeded, but Iris Live could not be started automatically. Open it from the Start menu."
LangString LaunchWarning ${LANG_RUSSIAN} "Установка завершена, но Iris Live не запустился автоматически. Откройте его из меню «Пуск»."
LangString WrongPlatform ${LANG_ENGLISH} "Iris Live requires Windows 10 x64 or newer."
LangString WrongPlatform ${LANG_RUSSIAN} "Для Iris Live нужна Windows 10 x64 или новее."
LangString InvalidUninstallLocation ${LANG_ENGLISH} "Uninstaller is not running from its registered installation directory. No files were removed."
LangString InvalidUninstallLocation ${LANG_RUSSIAN} "Программа удаления запущена не из зарегистрированной папки. Файлы не удалены."

; Both install and uninstall hold one channel-specific mutex for their lifetime.
!macro GuardSetupMutex
  System::Call 'kernel32::CreateMutexW(p0,i0,w"Global\KobaProduction.IrisLive.${CHANNEL}.Setup")p.r0 ?e'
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
  File "/oname=IrisMaintenance.exe" "${STAGE}\IrisMaintenance.exe"
  SetDetailsPrint both
  nsExec::ExecToStack '"$PLUGINSDIR\IrisMaintenance.exe" close "$INSTDIR"'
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
    ; Automation never launches a window. An in-app /UPDATE /RESTART is
    ; explicitly requested by the user after UAC and resumes tray residency.
    StrCpy $LaunchSelected ${BST_UNCHECKED}
    ${GetParameters} $R0
    ClearErrors
    ${GetOptions} $R0 "/RESTART" $R2
    ${IfNot} ${Errors}
      StrCpy $LaunchSelected ${BST_CHECKED}
    ${EndIf}
  ${EndIf}
  StrCpy $PreviousAutoStart ""
  ClearErrors
  ReadRegDWORD $R0 HKLM "${PRODUCT_REG}" "AutoStart"
  ${IfNot} ${Errors}
    StrCpy $StartupSelected $R0
    StrCpy $PreviousAutoStart $R0
  ${EndIf}
  ReadRegStr $PreviousRun HKLM "${STARTUP_REG}" "${STARTUP_NAME}"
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
  File "${STAGE}\IrisLive.exe"
  File "${STAGE}\LICENSE"
  File "${STAGE}\THIRD_PARTY_NOTICES.md"
  SetOutPath "$PLUGINSDIR\iris-payload\models"
  File "${STAGE}\models\en-ru-uk.tzf"
  File "${STAGE}\models\silero_vad.onnx"
  SetOutPath "$PLUGINSDIR\iris-payload"
  File "${STAGE}\app-installation.json"
  File "${STAGE}\app-owned-files.json"
  SetOutPath "$PLUGINSDIR"
  SetDetailsPrint both
  DetailPrint "Installing Iris Live to: $INSTDIR"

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
  CreateShortCut "$SMPROGRAMS\Koba Production\${PRODUCT_NAME}\${PRODUCT_NAME}.lnk" "$INSTDIR\IrisLive.exe"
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
  WriteRegStr HKLM "${PRODUCT_REG}" "DisplayIcon" "$INSTDIR\IrisLive.exe"
  IfErrors rollback
  WriteRegStr HKLM "${PRODUCT_REG}" "URLInfoAbout" "https://github.com/KobaProduction/IrisLiveSTT"
  IfErrors rollback
  WriteRegDWORD HKLM "${PRODUCT_REG}" "NoModify" 1
  IfErrors rollback
  WriteRegDWORD HKLM "${PRODUCT_REG}" "NoRepair" 1
  IfErrors rollback

  ; Use the built-in NSIS registry operations. HKLM Run executes the signed-in
  ; user's application without elevation or an extra interpreter.
  ClearErrors
  ${If} $StartupSelected == ${BST_CHECKED}
    WriteRegStr HKLM "${STARTUP_REG}" "${STARTUP_NAME}" '$\"$INSTDIR\IrisLive.exe$\" --background'
    IfErrors rollback
  ${Else}
    DeleteRegValue HKLM "${STARTUP_REG}" "${STARTUP_NAME}"
    IfErrors rollback
  ${EndIf}
  WriteRegDWORD HKLM "${PRODUCT_REG}" "AutoStart" $StartupSelected
  IfErrors rollback

  ExecWait '"$PLUGINSDIR\IrisMaintenance.exe" commit "$INSTDIR"' $R4
  ${If} $R4 != 0
    Goto rollback
  ${EndIf}
  DetailPrint "Iris Live verified installation committed."
  ${If} $LaunchSelected == ${BST_CHECKED}
    ; ExecShell/ExecWait would inherit Setup's elevated administrator token.
    ; Only a positive COM ShellDispatch result is an acceptable user launch.
    ; The plug-in is embedded inside NSIS, no external scripts/process manager.
    SetOutPath "$INSTDIR"
    ; NSIS -PPO expands source macros without loading third-party plug-ins.
    ; Only skip this runtime call for the separate UTF-8 localization probe;
    ; the actual Setup compilation still embeds and validates StdUtils.
!ifndef IRIS_NSIS_LOCALE_PREPROCESS
    ${StdUtils.ExecShellAsUser} $R4 "$INSTDIR\IrisLive.exe" "open" "--background"
!endif
    ${If} $R4 == "ok"
      nsExec::ExecToStack '"$PLUGINSDIR\IrisMaintenance.exe" await-launch "$INSTDIR"'
      Pop $R4
      Pop $R5
    ${EndIf}
    ${If} $R4 != "0"
      ${If} $R4 != "ok"
        MessageBox MB_ICONEXCLAMATION "$(LaunchWarning) ($R4)" /SD IDOK
      ${EndIf}
    ${EndIf}
  ${EndIf}
  Goto install_done

  rollback:
    ClearErrors
    ${If} $PreviousRun == ""
      DeleteRegValue HKLM "${STARTUP_REG}" "${STARTUP_NAME}"
    ${Else}
      WriteRegStr HKLM "${STARTUP_REG}" "${STARTUP_NAME}" "$PreviousRun"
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
      MessageBox MB_ICONSTOP "Iris Live setup failed. Automatic recovery also failed. Preserve the installation directory for repair." /SD IDOK
      Abort
    ${EndIf}
    Goto install_failed

  backup_failed:
    MessageBox MB_ICONSTOP "Could not back up the existing uninstaller. No application files were replaced." /SD IDOK
    Abort

  install_failed:
    MessageBox MB_ICONSTOP "Installation failed or the application is running. Close Iris Live and retry; existing user data was not deleted." /SD IDOK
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
  SetDetailsPrint both
  ExecWait '"$PLUGINSDIR\IrisMaintenance.exe" verify "$INSTDIR" "${CHANNEL}"' $R4
  ${If} $R4 != 0
    MessageBox MB_ICONSTOP "Installation verification failed. Files were preserved for repair." /SD IDOK
    Abort
  ${EndIf}
  ClearErrors
  DeleteRegValue HKLM "${STARTUP_REG}" "${STARTUP_NAME}"
  IfErrors uninstall_failed
  ClearErrors
  Delete "$INSTDIR\IrisLive.exe"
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
    MessageBox MB_ICONSTOP "Iris Live is still running or locked. No other product files were removed." /SD IDOK
    Abort
  uninstall_done:
SectionEnd
