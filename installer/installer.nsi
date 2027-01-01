!include "MUI2.nsh"

!ifndef VERSION
  !error "VERSION must be supplied via -DVERSION=<X.Y.Z> (single source of truth: Cargo.toml)"
!endif

!ifndef ARCH
  !define ARCH "x64"
!endif

!ifndef SRC_EXE
  !define SRC_EXE "..\target\release\runecall.exe"
!endif

!define APP_NAME "Runecall"
!define EXE_NAME "runecall.exe"
!define PUBLISHER "nerhZ"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_NAME}"

Name "${APP_NAME} ${VERSION}"
OutFile "..\dist-installer\Runecall_${VERSION}_${ARCH}-setup.exe"
InstallDir "$LOCALAPPDATA\${APP_NAME}"
RequestExecutionLevel user
Unicode True
SetCompressor /SOLID lzma

!define MUI_ICON "..\icons\icon.ico"
!define MUI_UNICON "..\icons\icon.ico"
!define MUI_ABORTWARNING

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

; Cleanly stop any running instance before replacing or removing the binary.
!macro StopRunningApp
  nsExec::ExecToLog 'taskkill /F /IM "${EXE_NAME}"'
  Sleep 400
!macroend

Section "Install"
  !insertmacro StopRunningApp

  SetOutPath "$INSTDIR"
  File "/oname=${EXE_NAME}" "${SRC_EXE}"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; Start Menu shortcut
  CreateShortcut "$SMPROGRAMS\${APP_NAME}.lnk" "$INSTDIR\${EXE_NAME}" "" "$INSTDIR\${EXE_NAME}" 0

  ; Add/Remove Programs (per-user HKCU, no UAC prompt required)
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${EXE_NAME},0"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1

  ; Launch immediately (covers both interactive install and silent /S auto-updates)
  Exec '"$INSTDIR\${EXE_NAME}"'
SectionEnd

Section "Uninstall"
  !insertmacro StopRunningApp

  ; Clean up autostart Task Scheduler task and legacy HKCU\Run entry
  nsExec::ExecToLog 'schtasks.exe /Delete /TN "${APP_NAME}" /F'
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${APP_NAME}"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "${APP_NAME}"

  Delete "$SMPROGRAMS\${APP_NAME}.lnk"
  Delete "$INSTDIR\${EXE_NAME}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"

  DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
