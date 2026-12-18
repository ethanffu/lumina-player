; DRAFT / UNVERIFIED ON WINDOWS.
;
; NSIS 3 installer script for Lumina Player (Windows x64 pilot).
; Unsigned draft: no code signing, no secrets, no update channel, no release
; trigger. The installer is per-user (HKCU) and does not require elevation.
;
; Compile from the repository root on Windows with NSIS 3.x (makensis):
;   makensis /DAPP_VERSION=0.1.0 packaging\windows\lumina-player.nsi
;
; Prerequisites:
;   - `dist\windows\stage\Lumina Player\` populated by
;     `packaging/windows/stage-windows-portable.sh` (or override STAGE_DIR)
;   - NSIS 3.x installed (makensis on PATH)
;
; All file paths are relative to the repository root, which is the working
; directory used by the command above.

Unicode true

!include "MUI2.nsh"

!ifndef APP_VERSION
    !define APP_VERSION "0.1.0"
!endif
!ifndef STAGE_DIR
    !define STAGE_DIR "dist\windows\stage\Lumina Player"
!endif
!ifndef OUT_FILE
    !define OUT_FILE "dist\windows\Lumina_Player-${APP_VERSION}-win64-setup.exe"
!endif

!define APP_NAME "Lumina Player"
!define APP_PUBLISHER "Lumina Player Contributors"
!define APP_URL "https://github.com/ethanffu/lumina-player"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\LuminaPlayer"

Name "${APP_NAME} ${APP_VERSION}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\Lumina Player"
InstallDirRegKey HKCU "Software\LuminaPlayer" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "${APP_NAME} ${APP_VERSION}"

ShowInstDetails show
ShowUninstDetails show

!define MUI_ABORTWARNING
!define MUI_ICON "assets\windows\lumina-player.ico"
!define MUI_UNICON "assets\windows\lumina-player.ico"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"

Section "Install Lumina Player" SecInstall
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
    WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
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
