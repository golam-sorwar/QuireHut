; Full offline Windows installer hooks (carries the Microsoft WebView2 runtime).
!include "${TAURIDIR}\installer-common.nsh"

!macro NSIS_HOOK_PREINSTALL
  !insertmacro QUIREHUT_REPLACE_FOLIOFERN
!macroend
