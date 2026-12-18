; UNVERIFIED ON WINDOWS (unsigned skeleton).
;
; NSIS 3 installer script for Lumina Player (Windows x64 pilot).
; Unsigned: no code signing, no secrets, no update channel. The installer is
; per-user (HKCU/%LOCALAPPDATA%) and does not require elevation.
;
; Compile from the repository root on Windows with NSIS 3.x (makensis):
;   makensis /DAPP_VERSION=0.1.0 packaging\windows\lumina-player.nsi
;
; Optional defines:
;   APP_VERSION  default: 0.1.0 (three-part MAJOR.MINOR.PATCH; keep in sync
;                with Cargo.toml; checked by packaging/windows/check-version-parity.sh)
;   STAGE_DIR    default: ..\..\dist\windows\stage\Lumina Player (relative to
;                this script's directory, which makensis uses as its working
;                directory unless /NOCD is passed)
;   OUT_FILE     default: ..\..\dist\windows\Lumina_Player-${APP_VERSION}-win64-unsigned-setup.exe
;
; Prerequisites:
;   - `dist\windows\stage\Lumina Player\` populated by
;     `packaging/windows/stage-windows-portable.sh` (or override STAGE_DIR)
;   - NSIS 3.x installed (makensis on PATH); see packaging/windows/README.md and
;     .github/workflows/release-windows.yml
;
; Relative defaults below are resolved against this script's directory because
; makensis changes to the script directory by default (do not pass /NOCD).

Unicode true

!include "MUI2.nsh"

!ifndef APP_VERSION
    !define APP_VERSION "0.1.0"
!endif
!ifndef STAGE_DIR
    !define STAGE_DIR "..\..\dist\windows\stage\Lumina Player"
!endif
!ifndef OUT_FILE
    !define OUT_FILE "..\..\dist\windows\Lumina_Player-${APP_VERSION}-win64-unsigned-setup.exe"
!endif

!define APP_NAME "Lumina Player"
!define APP_PUBLISHER "Lumina Player Contributors"
!define APP_URL "https://github.com/ethanffu/lumina-player"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\LuminaPlayer"

Name "${APP_NAME} ${APP_VERSION} (unsigned)"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\Lumina Player"
InstallDirRegKey HKCU "Software\LuminaPlayer" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "${APP_NAME} ${APP_VERSION} (unsigned)"

VIProductVersion "${APP_VERSION}.0"
VIAddVersionKey /LANG=1033 "ProductName" "${APP_NAME}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=1033 "FileVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=1033 "FileDescription" "${APP_NAME} installer (unsigned)"
VIAddVersionKey /LANG=1033 "CompanyName" "${APP_PUBLISHER}"
VIAddVersionKey /LANG=1033 "LegalCopyright" "Copyright (c) 2026 Lumina Player Contributors"

ShowInstDetails show
ShowUninstDetails show

!define MUI_ABORTWARNING
!define MUI_ICON "..\..\assets\windows\lumina-player.ico"
!define MUI_UNICON "..\..\assets\windows\lumina-player.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\lumina-player.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Launch Lumina Player"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"

Section "Install Lumina Player" SecInstall
    SetRegView 64
    SetShellVarContext current

    SetOutPath "$INSTDIR"
    File "${STAGE_DIR}\lumina-player.exe"
    File "${STAGE_DIR}\libmpv-2.dll"
    File "${STAGE_DIR}\LICENSE"
    File "${STAGE_DIR}\NOTICE"

    WriteUninstaller "$INSTDIR\uninstall.exe"

    WriteRegStr HKCU "Software\LuminaPlayer" "InstallDir" "$INSTDIR"

    CreateDirectory "$SMPROGRAMS\Lumina Player"
    CreateShortcut "$SMPROGRAMS\Lumina Player\Lumina Player.lnk" "$INSTDIR\lumina-player.exe"
    CreateShortcut "$SMPROGRAMS\Lumina Player\Uninstall Lumina Player.lnk" "$INSTDIR\uninstall.exe"

    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${APP_VERSION}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${APP_PUBLISHER}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\lumina-player.exe,0"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "${APP_URL}"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "Comments" "Unsigned Windows x64 pilot build"
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
    SetRegView 64
    SetShellVarContext current

    Delete "$INSTDIR\lumina-player.exe"
    Delete "$INSTDIR\libmpv-2.dll"
    Delete "$INSTDIR\LICENSE"
    Delete "$INSTDIR\NOTICE"
    Delete "$INSTDIR\uninstall.exe"
    RMDir "$INSTDIR"

    Delete "$SMPROGRAMS\Lumina Player\Lumina Player.lnk"
    Delete "$SMPROGRAMS\Lumina Player\Uninstall Lumina Player.lnk"
    RMDir "$SMPROGRAMS\Lumina Player"

    DeleteRegKey HKCU "${UNINSTALL_KEY}"
    DeleteRegKey HKCU "Software\LuminaPlayer"
SectionEnd
