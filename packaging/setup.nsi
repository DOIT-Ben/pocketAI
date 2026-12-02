Unicode true
!include "MUI2.nsh"
!include "x64.nsh"
!include "WinVer.nsh"
!ifndef APP_VERSION
  !error "APP_VERSION is required"
!endif
!ifndef PAYLOAD_DIR
  !error "PAYLOAD_DIR is required"
!endif
!ifndef OUTPUT_FILE
  !error "OUTPUT_FILE is required"
!endif
!ifndef UNINSTALLER_OUT
  !error "UNINSTALLER_OUT is required"
!endif
!uninstfinalize 'copy /Y "%1" "${UNINSTALLER_OUT}" >nul' = 0
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\DeepSeek-Reflex"
Var AppExe

; Modern UI macros set their own icon during page generation. Configure
; those sources as well so they cannot replace the Reflex executable icon.
!define MUI_ICON "${PAYLOAD_DIR}\icon.ico"
!define MUI_UNICON "${PAYLOAD_DIR}\icon.ico"
Name "pocketAI ${APP_VERSION}"
OutFile "${OUTPUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\pocketAI"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID zlib
CRCCheck on
Icon "${PAYLOAD_DIR}\icon.ico"
UninstallIcon "${PAYLOAD_DIR}\icon.ico"
VIProductVersion "${APP_VERSION}.0"
VIAddVersionKey "ProductName" "pocketAI"
VIAddVersionKey "FileDescription" "pocketAI installer"
VIAddVersionKey "FileVersion" "${APP_VERSION}.0"
VIAddVersionKey "ProductVersion" "${APP_VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 DOIT-Ben and contributors"
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${PAYLOAD_DIR}\LICENSE"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION LaunchPocketAI
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  SetShellVarContext current
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "Requires Windows x64 / 需要 64 位 Windows。" /SD IDOK
    Abort
  ${EndIf}
  ${IfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "Requires Windows 10 or later / 需要 Windows 10 或更新版本。" /SD IDOK
    Abort
  ${EndIf}
  SetRegView 32
  ReadRegDWORD $0 HKLM "SOFTWARE\Microsoft\NET Framework Setup\NDP\v4\Full" "Release"
  ${If} $0 < 528040
    MessageBox MB_OK|MB_ICONSTOP "Install .NET Framework 4.8 first / 请先安装 .NET Framework 4.8。" /SD IDOK
    Abort
  ${EndIf}
  ReadRegStr $0 HKLM "SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    ReadRegStr $0 HKCU "Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${EndIf}
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    MessageBox MB_OK|MB_ICONSTOP "Install WebView2 Runtime first / 请先安装 WebView2 Runtime： https://developer.microsoft.com/microsoft-edge/webview2/" /SD IDOK
    Abort
  ${EndIf}
  SetRegView 64
FunctionEnd

Function LaunchPocketAI
  Exec '"$INSTDIR\$AppExe"'
FunctionEnd

Section "pocketAI (必需 / required)"
  SectionIn RO
  ; A still-running copy would hold the single-instance mutex, so a launch
  ; after setup would exit silently. Check the current install and the
  ; pre-rename legacy copies alike.
  StrCpy $AppExe "pocketAI.exe"
  IfFileExists "$INSTDIR\pocketAI.exe" check_current 0
  IfFileExists "$INSTDIR\DeepSeek-Reflex.exe" 0 check_legacy_float
  StrCpy $AppExe "DeepSeek-Reflex.exe"
check_current:
  ClearErrors
  FileOpen $0 "$INSTDIR\$AppExe" a
  IfErrors install_busy
  FileClose $0
check_legacy_float:
  IfFileExists "$LOCALAPPDATA\Programs\DeepSeekFloat\DeepSeekFloat.exe" 0 check_legacy_deepseek
  ClearErrors
  FileOpen $0 "$LOCALAPPDATA\Programs\DeepSeekFloat\DeepSeekFloat.exe" a
  IfErrors install_busy
  FileClose $0
check_legacy_deepseek:
  IfFileExists "$LOCALAPPDATA\Programs\DeepSeekFloat\DeepSeek.exe" 0 install_files
  ClearErrors
  FileOpen $0 "$LOCALAPPDATA\Programs\DeepSeekFloat\DeepSeek.exe" a
  IfErrors install_busy
  FileClose $0
  Goto install_files
install_busy:
  MessageBox MB_OK|MB_ICONSTOP "Please exit from the tray menu before upgrading / 请在托盘菜单中退出后重试。" /SD IDOK
  SetErrorLevel 1
  Abort
install_files:
  SetOutPath "$INSTDIR"
  SetOverwrite on
  File /r /x pocketAI.exe /x pocketAI.exe.config "${PAYLOAD_DIR}\*"
  File "/oname=$AppExe" "${PAYLOAD_DIR}\pocketAI.exe"
  File "/oname=$AppExe.config" "${PAYLOAD_DIR}\pocketAI.exe.config"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  ; Keep pre-rename program files. The chosen install directory may be the
  ; old directory or one of its descendants, and it may contain user files.
  ; Automatic legacy cleanup requires a separate, exact migration policy.
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "pocketAI"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "DOIT-Ben and contributors"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '$\"$INSTDIR\uninstall.exe$\"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '$\"$INSTDIR\uninstall.exe$\" /S'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\$AppExe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "https://github.com/DOIT-Ben/pocketAI"
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ExecWait '"$INSTDIR\$AppExe" --refresh-install' $1
  StrCmp $1 0 install_shortcut
  MessageBox MB_OK|MB_ICONSTOP "Shortcut migration failed / 快捷方式迁移尚未完成，下次启动时会重试。" /SD IDOK
install_shortcut:
  CreateDirectory "$SMPROGRAMS\pocketAI"
  CreateShortcut "$SMPROGRAMS\pocketAI\pocketAI.lnk" "$INSTDIR\$AppExe"
  StrCpy $0 "$SMPROGRAMS\pocketAI\pocketAI.lnk"
  Call RegisterTaskbarShortcut
SectionEnd

Section /o "桌面快捷方式 / Desktop shortcut"
  CreateShortcut "$DESKTOP\pocketAI.lnk" "$INSTDIR\$AppExe"
  StrCpy $0 "$DESKTOP\pocketAI.lnk"
  Call RegisterTaskbarShortcut
SectionEnd

Section /o "登录后驻留托盘 / Start on sign-in"
  CreateShortcut "$SMSTARTUP\pocketAI.lnk" "$INSTDIR\$AppExe" "--background"
  StrCpy $0 "$SMSTARTUP\pocketAI.lnk"
  Call RegisterTaskbarShortcut
SectionEnd

Function RegisterTaskbarShortcut
  ExecWait '"$INSTDIR\$AppExe" "--register-shortcut=$0"' $1
  StrCmp $1 0 registered
  MessageBox MB_OK|MB_ICONSTOP "Shortcut registration failed / 快捷方式注册失败，请重试安装。" /SD IDOK
  SetErrorLevel 1
  Abort
registered:
FunctionEnd

Function un.onInit
  SetShellVarContext current
  SetRegView 64
  StrCpy $AppExe "pocketAI.exe"
  IfFileExists "$INSTDIR\pocketAI.exe" uninstall_current 0
  IfFileExists "$INSTDIR\DeepSeek-Reflex.exe" 0 uninstall_ready
  StrCpy $AppExe "DeepSeek-Reflex.exe"
uninstall_current:
  ClearErrors
  FileOpen $0 "$INSTDIR\$AppExe" a
  IfErrors uninstall_busy
  FileClose $0
  Return
uninstall_busy:
  MessageBox MB_OK|MB_ICONSTOP "Please exit from the tray menu before uninstalling / 请在托盘菜单中退出后再卸载。" /SD IDOK
  SetErrorLevel 1
  Abort
uninstall_ready:
FunctionEnd

Section "Uninstall"
  !include "${PAYLOAD_DIR}\..\uninstall-files.nsh"
  Delete "$INSTDIR\$AppExe"
  Delete "$INSTDIR\$AppExe.config"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "InstallLocation"
  ${If} $0 == $INSTDIR
    Delete "$SMPROGRAMS\pocketAI\pocketAI.lnk"
    RMDir "$SMPROGRAMS\pocketAI"
    Delete "$DESKTOP\pocketAI.lnk"
    Delete "$SMSTARTUP\pocketAI.lnk"
    DeleteRegKey HKCU "${UNINSTALL_KEY}"
  ${EndIf}
  ; Never delete the APPDATA preferences / WebView2 profile, or recurse through user files.
SectionEnd
