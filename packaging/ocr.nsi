; The part that reads letters off scanned pages (ocr/), for Datspin PDF on Windows: for one user, no administrator's rights.
; makensis -DOUT=... -DFROM=folder -DVERSION=... (scripts/ocr.sh)
Unicode true
SetCompressor /SOLID lzma
ManifestDPIAware true
!include MUI2.nsh
!include FileFunc.nsh
!include x64.nsh
!define NAME "Datspin PDF OCR"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"
Name "${NAME}"
OutFile "${OUT}"
; Datspin PDF looks for it here (src/ocr.rs)
InstallDir "$LOCALAPPDATA\${NAME}"
RequestExecutionLevel user
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "FileDescription" "${NAME}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Takahiro Yoshida; NDLOCR-Lite (c) National Diet Library, Japan, CC BY 4.0"
!define MUI_ICON "${FROM}\icon.ico"
!define MUI_UNICON "${FROM}\icon.ico"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Japanese"
!insertmacro MUI_LANGUAGE "English"
LangString Busy ${LANG_JAPANESE} "文字の認識が動いています。Datspin PDF を閉じてから「再試行」を押してください。"
LangString Busy ${LANG_ENGLISH} "Letters are being read. Close Datspin PDF, then press Retry."
LangString Need ${LANG_JAPANESE} "この部品には Microsoft Visual C++ 再頒布可能パッケージ（x64）が必要ですが、この PC には見つかりません。$\n$\nMicrosoft の配布ページを開きますか？"
LangString Need ${LANG_ENGLISH} "This part needs the Microsoft Visual C++ Redistributable (x64), which is not on this PC.$\n$\nOpen Microsoft's page for it?"

!macro FREE
  again:
  ClearErrors
  IfFileExists "$INSTDIR\datspin-ocr.exe" 0 free
  Delete "$INSTDIR\datspin-ocr.exe"
  IfErrors 0 free
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(Busy)" /SD IDCANCEL IDRETRY again
  Abort
  free:
!macroend

Section
  !insertmacro FREE
  SetOutPath "$INSTDIR"
  File "${FROM}\datspin-ocr.exe"
  File "${FROM}\onnxruntime.dll"
  File "${FROM}\LICENSES.txt"
  SetOutPath "$INSTDIR\models"
  File "${FROM}\models\*.onnx"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "${KEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "Publisher" "yoshida-kd"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" $0
  ; ONNX Runtime needs these of the system
  ${DisableX64FSRedirection}
  IfFileExists "$SYSDIR\msvcp140_1.dll" 0 missing
  IfFileExists "$SYSDIR\vcruntime140_1.dll" there missing
  missing:
  MessageBox MB_YESNO|MB_ICONINFORMATION "$(Need)" /SD IDNO IDNO there
  ExecShell "open" "https://learn.microsoft.com/cpp/windows/latest-supported-vc-redist"
  there:
  ${EnableX64FSRedirection}
SectionEnd

Section Uninstall
  !insertmacro FREE
  Delete "$INSTDIR\onnxruntime.dll"
  Delete "$INSTDIR\LICENSES.txt"
  Delete "$INSTDIR\uninstall.exe"
  Delete "$INSTDIR\models\*.onnx"
  RMDir "$INSTDIR\models"
  ; the models as made ready for this PC
  Delete "$INSTDIR\cache\*.*"
  RMDir "$INSTDIR\cache"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${KEY}"
SectionEnd
