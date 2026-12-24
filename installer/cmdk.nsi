; Instalator CMDK dla bieżącego użytkownika, bez uprawnień administratora.
; makensis /DEXE=ścieżka\cmdk.exe /DOUT=ścieżka\setup.exe installer\cmdk.nsi
Unicode true
!include MUI2.nsh
!include LogicLib.nsh
!include x64.nsh
!include WinVer.nsh

!ifndef VERSION
  !define VERSION "1.0.0"
!endif
!define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\CMDK"

Name "CMDK"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\CMDK"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ManifestDPIAware true
VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "CMDK"
VIAddVersionKey FileDescription "Instalator CMDK"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey LegalCopyright ""

!define MUI_ICON "..\resources\cmdk.ico"
!define MUI_FINISHPAGE_TEXT "W każdym nowym oknie CMD, PowerShell lub Windows Terminal wpisz: cmdk"
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "Uruchom CMDK"
!define MUI_FINISHPAGE_RUN_FUNCTION Launch
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Polish"

Function Launch
  SetOutPath "$PROFILE"
  ExecShell "open" "$SMPROGRAMS\CMDK.lnk"
FunctionEnd

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "CMDK wymaga 64-bitowego systemu Windows." /SD IDOK
    Abort
  ${EndIf}
  ${IfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "CMDK wymaga Windows 10 w wersji 1809 lub nowszej." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

; Działającego programu Windows nie pozwala nadpisać. Nie zamykamy go siłą, bo mogą w nim trwać polecenia.
!macro Free un
Function ${un}Free
  retry:
  ${If} ${FileExists} "$INSTDIR\cmdk.exe"
    ClearErrors
    FileOpen $0 "$INSTDIR\cmdk.exe" a
    ${If} ${Errors}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "CMDK jest uruchomiony. Zamknij go (/exit) i spróbuj ponownie." /SD IDCANCEL IDRETRY retry
      SetErrorLevel 2
      Abort
    ${EndIf}
    FileClose $0
  ${EndIf}
FunctionEnd
!macroend
!insertmacro Free ""
!insertmacro Free "un."

Section
  Call Free
  SetOutPath "$INSTDIR"
  File "/oname=cmdk.exe" "${EXE}"
  ; Pozostałość po wersji 0.1 z oknem.
  Delete "$INSTDIR\WebView2Loader.dll"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  ; Skróty startują w katalogu użytkownika.
  SetOutPath "$PROFILE"
  CreateShortcut "$SMPROGRAMS\CMDK.lnk" "$INSTDIR\cmdk.exe"
  CreateShortcut "$DESKTOP\CMDK.lnk" "$INSTDIR\cmdk.exe"
  nsExec::ExecToLog '"$INSTDIR\cmdk.exe" --path-add'
  Pop $0
  WriteRegStr HKCU "${UNINST}" "DisplayName" "CMDK"
  WriteRegStr HKCU "${UNINST}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST}" "DisplayIcon" "$INSTDIR\cmdk.exe"
  WriteRegStr HKCU "${UNINST}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST}" "NoRepair" 1
SectionEnd

; Historia i ustawienia (%LOCALAPPDATA%\dev.cmdk.desktop) zostają.
Section Uninstall
  Call un.Free
  nsExec::ExecToLog '"$INSTDIR\cmdk.exe" --path-remove'
  Pop $0
  Delete "$SMPROGRAMS\CMDK.lnk"
  Delete "$DESKTOP\CMDK.lnk"
  Delete "$INSTDIR\cmdk.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINST}"
SectionEnd
