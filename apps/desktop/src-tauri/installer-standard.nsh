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

; Keep a valid version in $R0 or clear it to try the next registration.
; Full skips WebView2 installation for any nonempty entry, even 0.0.0.0.
; Keep the repair advice in $R1 if the remaining entries are missing.
Function ValidateQuireHutRuntime
  ${IfNot} $R0 == ""
    ; VersionCompare accepts partial versions and suffixes. Require an exact
    ; round trip through the four unsigned 16-bit Windows version fields first.
    Push $R2
    Push $R3
    Push $R4
    Push $R5
    ${WordFind} $R0 "." "+1" $R2
    ${WordFind} $R0 "." "+2" $R3
    ${WordFind} $R0 "." "+3" $R4
    ${WordFind} $R0 "." "+4" $R5
    IntOp $R2 $R2 & 0xffff
    IntOp $R3 $R3 & 0xffff
    IntOp $R4 $R4 & 0xffff
    IntOp $R5 $R5 & 0xffff
    ${IfNot} $R0 S== "$R2.$R3.$R4.$R5"
    ${OrIf} $R0 == "0.0.0.0"
      StrCpy $R0 ""
      StrCpy $R1 "Setup could not verify the Microsoft WebView2 version. Repair WebView2 or ask your administrator for help."
    ${EndIf}
    Pop $R5
    Pop $R4
    Pop $R3
    Pop $R2
  ${EndIf}
FunctionEnd

Function CheckQuireHutRuntime
  ; GUI initialization and the silent-install section share the same check.
  ${If} $QuireHutRuntimeChecked == "1"
    Return
  ${EndIf}
  Push $R0
  Push $R1
  StrCpy $R1 "Microsoft WebView2 is missing. This computer needs the full offline installer. Download ${FULL_OFFLINE_NAME} from ${FULL_OFFLINE_URL}."
  ReadRegStr $R0 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_CLIENT}" "pv"
  Call ValidateQuireHutRuntime
  ${If} $R0 == ""
    ReadRegStr $R0 HKLM "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_CLIENT}" "pv"
    Call ValidateQuireHutRuntime
  ${EndIf}
  ${If} $R0 == ""
    ReadRegStr $R0 HKCU "Software\Microsoft\EdgeUpdate\Clients\${WEBVIEW2_CLIENT}" "pv"
    Call ValidateQuireHutRuntime
  ${EndIf}
  ${If} $R0 == ""
    DetailPrint "$R1 Setup will not download or update WebView2."
    ${IfNot} ${Silent}
      MessageBox MB_OK|MB_ICONEXCLAMATION "$R1$\r$\n$\r$\nSetup will not download or update WebView2."
    ${EndIf}
    Pop $R1
    Pop $R0
    SetErrorLevel 2
    ${If} ${Silent}
      Abort
    ${EndIf}
    Quit
  ${EndIf}
  ; This is a Browser-only floor, not an installation requirement for the other tools.
  ${VersionCompare} $R0 "${BROWSER_WEBVIEW2_MIN}" $R1
  ${If} $R1 == "2"
    DetailPrint "Microsoft WebView2 $R0 is older than the minimum for local Browser trials (${BROWSER_WEBVIEW2_MIN}). The other tools can still be installed. Ask your administrator to update WebView2. Updating WebView2 will not enable Browser in this version. Setup will not download or update WebView2. ${BROWSER_UPGRADE}"
    ${IfNot} ${Silent}
      MessageBox MB_OK|MB_ICONEXCLAMATION "Microsoft WebView2 $R0 is older than the minimum for local Browser trials (${BROWSER_WEBVIEW2_MIN}).$\r$\n$\r$\nThe other tools can still be installed. Ask your administrator to update WebView2. Updating WebView2 will not enable Browser in this version. Setup will not download or update WebView2.$\r$\n$\r$\n${BROWSER_UPGRADE}"
    ${EndIf}
  ${EndIf}
  Pop $R1
  Pop $R0
  StrCpy $QuireHutRuntimeChecked "1"
FunctionEnd

!macro NSIS_HOOK_PREINSTALL
  !insertmacro QUIREHUT_REPLACE_FOLIOFERN
!macroend
