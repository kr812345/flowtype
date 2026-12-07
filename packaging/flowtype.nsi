; Compile using makensis -DEXE=absolute-path-to-exe -DOUTPUT=absolute-path-to-installer flowtype.nsi
Unicode true
!include "MUI2.nsh"
!include "x64.nsh"
!ifndef EXE
  !error "Provide -DEXE=... pointing to the release flowtype.exe"
!endif
!ifndef OUTPUT
  !define OUTPUT "Flowtype-setup.exe"
!endif
Name "Flowtype"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\Flowtype"
RequestExecutionLevel user
SetCompressor /SOLID lzma
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Flowtype"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "Flowtype requires 64-bit Windows."
    Abort
  ${EndIf}
FunctionEnd

Section "Flowtype"
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  SetOverwrite on
  ClearErrors
  File /oname=flowtype.exe "${EXE}"
  IfErrors failed
  WriteUninstaller "$INSTDIR\uninstall.exe"
  IfErrors failed
  CreateShortcut "$SMPROGRAMS\Flowtype.lnk" "$INSTDIR\flowtype.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Flowtype"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "0.1.0"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  Goto done
  failed:
    SetErrorLevel 1
    Abort "Installation did not complete. Close Flowtype and retry."
  done:
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  Delete "$INSTDIR\flowtype.exe"
  Delete "$SMPROGRAMS\Flowtype.lnk"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
