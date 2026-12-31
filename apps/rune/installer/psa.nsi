; The Windows installer for the Rune app, per user with no administrator prompt.
; scripts/installer.sh passes PRODUCT, EXE, VERSION, NUMBERS (VERSION without -alpha), SOURCE, ICON and OUTFILE, and
; EXTRA for a second program installed beside the app.
; It only ever writes its own program folder, its shortcuts and its uninstall entry. The data,
; settings and documents folders are never touched, installing or removing.
Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!include MUI2.nsh
!include FileFunc.nsh

!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}"

Name "${PRODUCT}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\${PRODUCT}"
InstallDirRegKey HKCU "${UNINSTKEY}" "InstallLocation"
BrandingText "${PRODUCT} ${VERSION}"

VIProductVersion "${NUMBERS}.0"
VIAddVersionKey "ProductName" "${PRODUCT}"
VIAddVersionKey "FileDescription" "${PRODUCT} installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" ""

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}.exe"
; The "show readme" box, used for the desktop shortcut.
!define MUI_FINISHPAGE_SHOWREADME ""
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Create a desktop shortcut"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION DesktopShortcut
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; A running program cannot be opened for writing: ask for it to be closed. It is never stopped.
!macro CheckClosed UN FILE
  Function ${UN}Closed_${FILE}
    again:
    IfFileExists "$INSTDIR\${FILE}.exe" 0 free
    ClearErrors
    FileOpen $0 "$INSTDIR\${FILE}.exe" a
    IfErrors busy
    FileClose $0
    Goto free
    busy:
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${FILE}.exe is running. Close ${PRODUCT}, then choose Retry." /SD IDCANCEL IDRETRY again
    Abort "${PRODUCT} is running."
    free:
  FunctionEnd
!macroend
!insertmacro CheckClosed "" "${EXE}"
!insertmacro CheckClosed "un." "${EXE}"
!ifdef EXTRA
!insertmacro CheckClosed "" "${EXTRA}"
!insertmacro CheckClosed "un." "${EXTRA}"
!endif

Function DesktopShortcut
  CreateShortcut "$DESKTOP\${PRODUCT}.lnk" "$INSTDIR\${EXE}.exe"
FunctionEnd

Section
  Call Closed_${EXE}
  !ifdef EXTRA
    Call Closed_${EXTRA}
  !endif
  SetOutPath "$INSTDIR"
  File "${SOURCE}/${EXE}.exe"
  !ifdef EXTRA
    File "${SOURCE}/${EXTRA}.exe"
  !endif
  File "${SOURCE}/LICENSE.txt"
  File "${SOURCE}/THIRD-PARTY-NOTICES.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\${EXE}.exe"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTKEY}" "DisplayIcon" '"$INSTDIR\${EXE}.exe"'
  WriteRegStr HKCU "${UNINSTKEY}" "Publisher" "psa"
  WriteRegStr HKCU "${UNINSTKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTKEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINSTKEY}" "EstimatedSize" "$0"
SectionEnd

Section "Uninstall"
  Call un.Closed_${EXE}
  Delete "$INSTDIR\${EXE}.exe"
  !ifdef EXTRA
    Call un.Closed_${EXTRA}
    Delete "$INSTDIR\${EXTRA}.exe"
  !endif
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\THIRD-PARTY-NOTICES.txt"
  Delete "$INSTDIR\uninstall.exe"
  ; Only if empty.
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${PRODUCT}.lnk"
  Delete "$DESKTOP\${PRODUCT}.lnk"
  DeleteRegKey HKCU "${UNINSTKEY}"
SectionEnd
