; Standard Windows installer hooks (requires an existing Microsoft WebView2 runtime; never downloads anything).
!include "${TAURIDIR}\installer-common.nsh"
!include "WordFunc.nsh"

!define WEBVIEW2_CLIENT "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
!define FULL_OFFLINE_NAME "QuireHut-windows-x64-setup.exe"
!define FULL_OFFLINE_URL "https://github.com/golam-sorwar/QuireHut/releases/latest"
!define BROWSER_WEBVIEW2_MIN "101.0.1210.39"
!define BROWSER_UPGRADE "Browser and Reader Mode are unavailable in this version. If upgrading from 1.3.0 or 1.3.1, copy important addresses, save drafts and articles as files, then close Browser before installing."

Var QuireHutRuntimeChecked

; Check before any upgrade page can remove an earlier installation.
!define MUI_CUSTOMFUNCTION_GUIINIT CheckQuireHutRuntime

; Silent installs have no GUI. This hidden section precedes the install section.
Section -CheckRuntime
  Call CheckQuireHutRuntime
SectionEnd

Function CheckQuireHutRuntime
  ; GUI initialization and the silent-install section share the same check.
  ${If} $QuireHutRuntimeChecked == "1"
    Return
  ${EndIf}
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
    DetailPrint "Microsoft WebView2 is missing. This computer needs the full offline installer: ${FULL_OFFLINE_NAME} (${FULL_OFFLINE_URL}). Setup will not download or update WebView2."
    ${IfNot} ${Silent}
      MessageBox MB_OK|MB_ICONEXCLAMATION "Microsoft WebView2 is missing. This computer needs the full offline installer.$\r$\n$\r$\nDownload ${FULL_OFFLINE_NAME} from:$\r$\n${FULL_OFFLINE_URL}$\r$\n$\r$\nSetup will not download or update WebView2."
    ${EndIf}
    SetErrorLevel 2
    ${If} ${Silent}
      Abort
    ${EndIf}
    Quit
  ${EndIf}
  ; This is a Browser-only floor, not an installation requirement for offline tools.
  Push $R1
  ${VersionCompare} $R0 "${BROWSER_WEBVIEW2_MIN}" $R1
  ${If} $R1 == "2"
    DetailPrint "Microsoft WebView2 $R0 is older than the minimum for local Browser trials (${BROWSER_WEBVIEW2_MIN}). Offline tools can still be installed. Ask your administrator to update WebView2. Updating WebView2 will not enable Browser in this version. Setup will not download or update WebView2. ${BROWSER_UPGRADE}"
    ${IfNot} ${Silent}
      MessageBox MB_OK|MB_ICONEXCLAMATION "Microsoft WebView2 $R0 is older than the minimum for local Browser trials (${BROWSER_WEBVIEW2_MIN}).$\r$\n$\r$\nOffline tools can still be installed. Ask your administrator to update WebView2. Updating WebView2 will not enable Browser in this version. Setup will not download or update WebView2.$\r$\n$\r$\n${BROWSER_UPGRADE}"
    ${EndIf}
  ${EndIf}
  Pop $R1
  Pop $R0
  StrCpy $QuireHutRuntimeChecked "1"
FunctionEnd

!macro NSIS_HOOK_PREINSTALL
  !insertmacro QUIREHUT_REPLACE_FOLIOFERN
!macroend
