; The Windows installer: for one user, no administrator's rights. In the place and under the name of the earlier (webview)
; version, which it replaces. makensis -DOUT=... -DFROM=folder -DVERSION=... (scripts/bundle.sh)
Unicode true
SetCompressor /SOLID lzma
ManifestDPIAware true
!include MUI2.nsh
!include FileFunc.nsh
!define NAME "Datspin PDF"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"
!define DATA "io.github.yoshida-kd.datspin-pdf"
Name "${NAME}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\${NAME}"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
RequestExecutionLevel user
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "FileDescription" "${NAME}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Takahiro Yoshida"
!define MUI_ICON "${FROM}\icon.ico"
!define MUI_UNICON "${FROM}\icon.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\datspin-pdf.exe"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Japanese"
!insertmacro MUI_LANGUAGE "English"
LangString Busy ${LANG_JAPANESE} "${NAME} を閉じてから「再試行」を押してください。"
LangString Busy ${LANG_ENGLISH} "Close ${NAME}, then press Retry."

!macro FREE
  ; a program that runs cannot be taken away
  again:
  ClearErrors
  IfFileExists "$INSTDIR\datspin-pdf.exe" 0 free
  Delete "$INSTDIR\datspin-pdf.exe"
  IfErrors 0 free
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(Busy)" /SD IDCANCEL IDRETRY again
  Abort
  free:
!macroend
!macro TOLD
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

Section
  !insertmacro FREE
  SetOutPath "$INSTDIR"
  File "${FROM}\datspin-pdf.exe"
  File "${FROM}\datspin-scan.exe"
  File "${FROM}\pdfium.dll"
  File "${FROM}\LICENSES.txt"
  ; what the webview version left: its loader and its browser's folder
  Delete "$INSTDIR\WebView2Loader.dll"
  RMDir /r "$LOCALAPPDATA\${DATA}\EBWebView"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\datspin-pdf.exe"
  WriteRegStr HKCU "${KEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" '"$INSTDIR\datspin-pdf.exe"'
  WriteRegStr HKCU "${KEY}" "Publisher" "yoshida-kd"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" $0
  ; offered under "Open with" and in Settings > Default apps; the default for .pdf is left to the user
  WriteRegStr HKCU "Software\Classes\DatspinPDF.Document" "" "PDF"
  WriteRegStr HKCU "Software\Classes\DatspinPDF.Document\DefaultIcon" "" '"$INSTDIR\datspin-pdf.exe",0'
  WriteRegStr HKCU "Software\Classes\DatspinPDF.Document\shell\open\command" "" '"$INSTDIR\datspin-pdf.exe" "%1"'
  WriteRegStr HKCU "Software\Classes\.pdf\OpenWithProgids" "DatspinPDF.Document" ""
  WriteRegStr HKCU "Software\Datspin PDF\Capabilities" "ApplicationName" "${NAME}"
  WriteRegStr HKCU "Software\Datspin PDF\Capabilities" "ApplicationDescription" "${NAME}"
  WriteRegStr HKCU "Software\Datspin PDF\Capabilities\FileAssociations" ".pdf" "DatspinPDF.Document"
  WriteRegStr HKCU "Software\RegisteredApplications" "${NAME}" "Software\Datspin PDF\Capabilities"
  !insertmacro TOLD
SectionEnd

Section Uninstall
  !insertmacro FREE
  Delete "$INSTDIR\datspin-scan.exe"
  Delete "$INSTDIR\pdfium.dll"
  Delete "$INSTDIR\LICENSES.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  ; the list of recent files and where each was left
  Delete "$APPDATA\${DATA}\native.json"
  Delete "$APPDATA\${DATA}\recent.json"
  Delete "$APPDATA\${DATA}\views.json"
  RMDir "$APPDATA\${DATA}"
  DeleteRegKey HKCU "${KEY}"
  DeleteRegValue HKCU "Software\Classes\.pdf\OpenWithProgids" "DatspinPDF.Document"
  DeleteRegKey HKCU "Software\Classes\DatspinPDF.Document"
  DeleteRegKey HKCU "Software\Datspin PDF"
  DeleteRegValue HKCU "Software\RegisteredApplications" "${NAME}"
  !insertmacro TOLD
SectionEnd
