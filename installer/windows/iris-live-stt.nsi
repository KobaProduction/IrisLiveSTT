; Iris Live STT Windows Setup: NSIS UI with Rust-owned transactional file updates.
; A failed or interrupted installation leaves the previous verified image
; recoverable; no service, keylogging or user-data directory is touched.
Unicode true
ManifestDPIAware true
!include "MUI2.nsh"
!include "x64.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"

!ifndef STAGE
!error "Pass -DSTAGE=<staged absolute Windows path>"
!endif
!ifndef CHANNEL
!error "Pass -DCHANNEL=stable or nightly"
!endif
!ifndef VERSION
!error "Pass -DVERSION=X.Y"
!endif
!ifndef REVISION
!error "Pass -DREVISION=<nightly revision, 0 for stable>"
!endif
!ifndef SETUP_OUT
!error "Pass -DSETUP_OUT=<new exe filename>"
!endif

!if "${CHANNEL}" == "nightly"
!define PRODUCT_NAME "Iris Live STT Nightly"
!define INSTALL_SUBDIR "Iris Live STT Nightly"
!define UNINSTALL_KEY "KobaProduction.ASR.Windows.Nightly"
!define DISPLAY_VERSION "${VERSION}.${REVISION}"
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
VIProductVersion "${VERSION}.0.0"
VIAddVersionKey "CompanyName" "Koba Production"
VIAddVersionKey "ProductName" "${PRODUCT_NAME}"
VIAddVersionKey "ProductVersion" "${DISPLAY_VERSION}"
VIAddVersionKey "FileDescription" "Iris Live STT Windows Setup"
VIAddVersionKey "FileVersion" "${VERSION}.0.0"
VIAddVersionKey "LegalCopyright" "Copyright (c) Koba Production"
InstallDir "$PROGRAMFILES64\Koba Production\${INSTALL_SUBDIR}"
RequestExecutionLevel admin
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUninstDetails show

!define PRODUCT_REG "Software\Microsoft\Windows\CurrentVersion\Uninstall\${UNINSTALL_KEY}"
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Russian"

Function .onInit
  SetRegView 64
  StrCpy $INSTDIR "$PROGRAMFILES64\Koba Production\${INSTALL_SUBDIR}"
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "Iris Live STT requires Windows x64."
    Abort
  ${EndIf}
FunctionEnd

Function un.onInit
  SetRegView 64
  StrCpy $INSTDIR "$PROGRAMFILES64\Koba Production\${INSTALL_SUBDIR}"
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "Iris Live STT requires Windows x64."
    Abort
  ${EndIf}
FunctionEnd

Section "Install" MainSection
  SetRegView 64
  InitPluginsDir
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
  WriteRegDWORD HKLM "${PRODUCT_REG}" "NoModify" 1
  IfErrors rollback
  WriteRegDWORD HKLM "${PRODUCT_REG}" "NoRepair" 1
  IfErrors rollback

  ExecWait '"$PLUGINSDIR\IrisMaintenance.exe" commit "$INSTDIR"' $R4
  ${If} $R4 != 0
    Goto rollback
  ${EndIf}
  DetailPrint "Iris Live STT verified installation committed."
  Goto install_done

  rollback:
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
    ${EndIf}
    ${If} $R5 != 0
      MessageBox MB_ICONSTOP "Iris Live STT setup failed. Automatic recovery also failed. Preserve the installation directory for repair."
      Abort
    ${EndIf}
    Goto install_failed

  backup_failed:
    MessageBox MB_ICONSTOP "Could not back up the existing uninstaller. No application files were replaced."
    Abort

  install_failed:
    MessageBox MB_ICONSTOP "Installation failed or the application is running. Close Iris Live STT and retry; existing user data was not deleted."
    Abort

  install_done:
SectionEnd

Section "Uninstall"
  SetRegView 64
  ; Use the same verifier before deleting an installation. Damaged or unknown
  ; files are never erased merely because a folder name matches.
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File "/oname=IrisMaintenance.exe" "${STAGE}\IrisMaintenance.exe"
  ExecWait '"$PLUGINSDIR\IrisMaintenance.exe" verify "$INSTDIR" "${CHANNEL}"' $R4
  ${If} $R4 != 0
    MessageBox MB_ICONSTOP "Installation verification failed. Files were preserved for repair."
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
    MessageBox MB_ICONSTOP "Iris Live STT is still running or locked. No other product files were removed."
    Abort
  uninstall_done:
SectionEnd
