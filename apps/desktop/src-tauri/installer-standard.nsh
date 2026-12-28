; Standard Windows installer hooks (requires an existing Microsoft WebView2 runtime; never downloads anything).
!include "${TAURIDIR}\installer-common.nsh"

!define WEBVIEW2_CLIENT "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
!define FULL_OFFLINE_NAME "QuireHut-windows-x64-setup.exe"
!define FULL_OFFLINE_URL "https://github.com/golam-sorwar/QuireHut/releases/latest"

; Check before any upgrade page can remove an earlier installation.
!define MUI_CUSTOMFUNCTION_GUIINIT CheckQuireHutRuntime

; Silent installs have no GUI. This hidden section precedes the install section.
Section -CheckRuntime
  Call CheckQuireHutRuntime
SectionEnd

Function CheckQuireHutRuntime
  Push $R0
  StrCpy $R0 ""
  ReadRegStr $R0 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_CLIENT}" "pv"
  ${If} $R0 == ""
  ${OrIf} $R0 == "0.0.0.0"
    ReadRegStr $R0 HKLM "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_CLIENT}" "pv"
  ${EndIf}
  ${If} $R0 == ""
  ${OrIf} $R0 == "0.0.0.0"
    ReadRegStr $R0 HKCU "Software\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_CLIENT}" "pv"
  ${EndIf}
  ${If} $R0 == ""
  ${OrIf} $R0 == "0.0.0.0"
    Pop $R0
    DetailPrint "This computer needs the full offline installer: ${FULL_OFFLINE_NAME} (${FULL_OFFLINE_URL})"
    ${IfNot} ${Silent}
      MessageBox MB_OK|MB_ICONEXCLAMATION "This computer needs the full offline installer.$\r$\n$\r$\nDownload ${FULL_OFFLINE_NAME} from:$\r$\n${FULL_OFFLINE_URL}"
    ${EndIf}
    SetErrorLevel 2
    ${If} ${Silent}
      Abort
    ${EndIf}
    Quit
  ${EndIf}
  Pop $R0
FunctionEnd

!macro NSIS_HOOK_PREINSTALL
  !insertmacro QUIREHUT_REPLACE_FOLIOFERN
!macroend
