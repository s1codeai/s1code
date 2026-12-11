Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "WinVer.nsh"

!define EXE "${APP_NAME}.exe"
!define DAEMON "s1-daemon.exe"
!define UNINSTALLER "Uninstall ${APP_NAME}.exe"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}"
!define SCHEME_KEY "Software\Classes\${URL_SCHEME}"

Name "${APP_NAME}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\${APP_NAME}"
BrandingText " "
ShowInstDetails nevershow
ShowUninstDetails nevershow
AutoCloseWindow true

VIProductVersion "${VI_VERSION}"
VIAddVersionKey /LANG=0 "ProductName" "${APP_NAME}"
VIAddVersionKey /LANG=0 "FileDescription" "${APP_NAME} Setup"
VIAddVersionKey /LANG=0 "ProductVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=0 "FileVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=0 "LegalCopyright" "s1code"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"

!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"

LangString RequiresWindows ${LANG_ENGLISH} "${APP_NAME} requires Windows 10 version 1809 or later."
LangString RequiresWindows ${LANG_SIMPCHINESE} "${APP_NAME} 需要 Windows 10 1809 或更高版本。"
LangString AppRunning ${LANG_ENGLISH} "${APP_NAME} is running. Select OK to close it and continue."
LangString AppRunning ${LANG_SIMPCHINESE} "${APP_NAME} 正在运行。选择“确定”将其关闭并继续。"
LangString CloseFailed ${LANG_ENGLISH} "${APP_NAME} could not be closed. Close it, then select Retry."
LangString CloseFailed ${LANG_SIMPCHINESE} "无法关闭 ${APP_NAME}。请先关闭它，再选择“重试”。"

Var AppWasRunning
Var Upgrading

!macro LOCKED PATH
  ${If} ${FileExists} "${PATH}"
    ClearErrors
    FileOpen $1 "${PATH}" a
    ${If} ${Errors}
      StrCpy $0 1
    ${Else}
      FileClose $1
    ${EndIf}
  ${EndIf}
!macroend

!macro PROCESSES UN
Function ${UN}Processes
  Exch $0
  Push $1
  InitPluginsDir
  File "/oname=$PLUGINSDIR\processes.ps1" "${PROCESSES_SCRIPT}"
  StrCpy $1 "$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe"
  ${IfNot} ${FileExists} "$1"
    StrCpy $1 "$SYSDIR\WindowsPowerShell\v1.0\powershell.exe"
  ${EndIf}
  nsExec::ExecToStack /TIMEOUT=60000 '"$1" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\processes.ps1" -Directory "$INSTDIR" -App "${EXE}" -Mode $0'
  Pop $1
  Pop $0
  Pop $1
  Exch $0
FunctionEnd

Function ${UN}CloseRunning
  Push $0
  Push $1
  Push "query"
  Call ${UN}Processes
  Pop $0
  ${If} $0 == "running"
    StrCpy $AppWasRunning 1
    MessageBox MB_OKCANCEL|MB_ICONINFORMATION "$(AppRunning)" /SD IDOK IDOK close
    Quit
  ${EndIf}
  close:
  Push "stop"
  Call ${UN}Processes
  Pop $0
  StrCpy $0 0
  !insertmacro LOCKED "$INSTDIR\${EXE}"
  !insertmacro LOCKED "$INSTDIR\${DAEMON}"
  ${If} $0 == 1
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(CloseFailed)" /SD IDCANCEL IDRETRY close
    SetErrorLevel 2
    Quit
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd
!macroend

!insertmacro PROCESSES ""
!insertmacro PROCESSES "un."

Function SetShortcutAppId
  Exch $1
  Exch
  Exch $0
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  Push $8
  Push $9
  System::Call 'ole32::CoInitializeEx(p 0, i 2) i .r9'
  System::Call 'ole32::CoCreateInstance(g "{00021401-0000-0000-C000-000000000046}", p 0, i 1, g "{000214F9-0000-0000-C000-000000000046}", *p .r2) i .r3'
  ${If} $3 = 0
    System::Call '$2->0(g "{0000010b-0000-0000-C000-000000000046}", *p .r4) i .r3'
    ${If} $3 = 0
      System::Call '$4->5(w r0, i 2) i .r3'
      ${If} $3 = 0
        System::Call '$2->0(g "{886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99}", *p .r5) i .r3'
        ${If} $3 = 0
          System::Call '*(&g16 "{9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}", i 5) p .r6'
          System::Call '*(&w${NSIS_MAX_STRLEN} r1) p .r7'
          System::Call '*(&i2 31, &i2 0, &i2 0, &i2 0, p r7, p 0) p .r8'
          System::Call '$5->6(p r6, p r8) i .r3'
          ${If} $3 = 0
            System::Call '$5->7() i .r3'
          ${EndIf}
          System::Free $8
          System::Free $7
          System::Free $6
          System::Call '$5->2()'
          ${If} $3 = 0
            System::Call '$4->6(p 0, i 1) i .r3'
          ${EndIf}
        ${EndIf}
      ${EndIf}
      System::Call '$4->2()'
    ${EndIf}
    System::Call '$2->2()'
  ${EndIf}
  ${If} $9 >= 0
    System::Call 'ole32::CoUninitialize()'
  ${EndIf}
  Pop $9
  Pop $8
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $0
  Pop $1
FunctionEnd

Function AddShortcut
  Exch $0
  CreateShortCut "$0" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0
  Push "$0"
  Push "${APP_ID}"
  Call SetShortcutAppId
  Pop $0
FunctionEnd

Function .onInit
  ${IfNot} ${AtLeastWin10}
  ${OrIfNot} ${AtLeastBuild} 17763
    MessageBox MB_OK|MB_ICONSTOP "$(RequiresWindows)" /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
  StrCpy $INSTDIR "$LOCALAPPDATA\Programs\${APP_NAME}"
FunctionEnd

Section
  StrCpy $Upgrading 0
  ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "InstallLocation"
  ${If} $0 == $INSTDIR
    StrCpy $Upgrading 1
  ${EndIf}
  Call CloseRunning
  RMDir /r "$INSTDIR"
  SetOutPath "$INSTDIR"
  File /r "${SOURCE_DIR}\*"
  WriteUninstaller "$INSTDIR\${UNINSTALLER}"

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "s1code"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\${UNINSTALLER}"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\${UNINSTALLER}" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0

  Push "$SMPROGRAMS\${APP_NAME}.lnk"
  Call AddShortcut
  ${If} $Upgrading == 0
  ${OrIf} ${FileExists} "$DESKTOP\${APP_NAME}.lnk"
    Push "$DESKTOP\${APP_NAME}.lnk"
    Call AddShortcut
  ${EndIf}
SectionEnd

Function .onInstSuccess
  ${IfNot} ${Silent}
  ${OrIf} $AppWasRunning == 1
    Exec '"$INSTDIR\${EXE}"'
  ${EndIf}
FunctionEnd

Function un.onInit
  ${If} "$INSTDIR" != "$LOCALAPPDATA\Programs\${APP_NAME}"
    SetErrorLevel 2
    Quit
  ${EndIf}
FunctionEnd

Section "Uninstall"
  Call un.CloseRunning
  nsExec::Exec /TIMEOUT=10000 '"$INSTDIR\${EXE}" --nsh-unregister'
  Pop $0
  ReadRegStr $0 HKCU "${SCHEME_KEY}\shell\open\command" ""
  ${If} $0 == '"$INSTDIR\${EXE}" "%1"'
    DeleteRegKey HKCU "${SCHEME_KEY}"
  ${EndIf}
  Delete "$SMPROGRAMS\${APP_NAME}.lnk"
  Delete "$DESKTOP\${APP_NAME}.lnk"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  RMDir /r "$INSTDIR"
SectionEnd
