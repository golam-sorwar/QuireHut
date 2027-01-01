; The moving picture beside the first and last page of both Windows installers.
; It uses only what Windows and NSIS bring along, runs for about two seconds and then rests.
; Every failure leaves the still picture, and never stops the setup.
!include "nsDialogs.nsh"
!include "${TAURIDIR}\artwork\scene.nsh"

; The size of back.bmp. Frames are drawn at this size and then fitted to the control.
!define SCENE_W 328
!define SCENE_H 628
!define SCENE_LENGTH 2200
!define SPI_GETCLIENTAREAANIMATION 0x1042
!define HALFTONE 4

Var SceneControl
Var SceneStart
Var SceneFrame    ; The bitmap in the control, and its size
Var SceneWidth
Var SceneHeight
; Memory contexts. All but the first keep their bitmap selected.
Var SceneScreen
Var SceneDraft
Var SceneBack
Var SceneSprites

; Draws one sprite of scene.nsh. $R1 is the time in milliseconds. Uses $R2 to $R7.
!macro QUIREHUT_SPRITE X Y W H ROW START LENGTH DX DY KIND
  StrCpy $R5 ${X}
  StrCpy $R6 ${Y}
  StrCpy $R7 255
  !if "${KIND}" != "still"
    ; $R2 runs from 0 to 1000.
    IntOp $R2 $R1 - ${START}
    IntOp $R2 $R2 * 1000
    IntOp $R2 $R2 / ${LENGTH}
    ${If} $R2 < 0
      StrCpy $R2 0
    ${ElseIf} $R2 > 1000
      StrCpy $R2 1000
    ${EndIf}
    !if "${KIND}" == "in"
      ; Slows down, goes slightly too far and settles. $R4 is the part of the way that is left.
      IntOp $R7 $R2 * 255
      IntOp $R7 $R7 / 400
      ${If} $R7 > 255
        StrCpy $R7 255
      ${EndIf}
      IntOp $R2 1000 - $R2
      IntOp $R3 $R2 * $R2
      IntOp $R3 $R3 / 1000
      IntOp $R4 $R3 * $R2
      IntOp $R4 $R4 / 1000
      IntOp $R4 $R4 * 21
      IntOp $R3 $R3 * 11
      IntOp $R4 $R4 - $R3
      IntOp $R4 $R4 / 10
    !else
      ; Starts and ends gently, and fades on the way.
      IntOp $R4 $R2 * $R2
      IntOp $R4 $R4 / 1000
      IntOp $R3 $R2 * 2
      IntOp $R3 3000 - $R3
      IntOp $R4 $R4 * $R3
      IntOp $R4 $R4 / 1000
      IntOp $R7 1000 - $R4
      IntOp $R7 $R7 * 255
      IntOp $R7 $R7 / 1000
    !endif
    IntOp $R3 $R4 * ${DX}
    IntOp $R3 $R3 / 1000
    IntOp $R5 $R5 + $R3
    IntOp $R3 $R4 * ${DY}
    IntOp $R3 $R3 / 1000
    IntOp $R6 $R6 + $R3
  !endif
  ${If} $R7 > 0
    ; The four bytes of BLENDFUNCTION: blend over, use the alpha of the sprite, and fade it by $R7.
    IntOp $R7 $R7 << 16
    IntOp $R7 $R7 | 0x01000000
    System::Call 'msimg32::AlphaBlend(p $SceneDraft, i $R5, i $R6, i ${W}, i ${H}, p $SceneSprites, i 0, i ${ROW}, i ${W}, i ${H}, i $R7)'
  ${EndIf}
!macroend

; Loads a picture into a memory context of its own. The result is 0 when it cannot.
!macro QUIREHUT_LOAD FILE RESULT
  File "/oname=$PLUGINSDIR\${FILE}" "${TAURIDIR}\artwork\${FILE}"
  ; As a section of memory, which keeps the alpha of each pixel.
  System::Call 'user32::LoadImage(p 0, t "$PLUGINSDIR\${FILE}", i 0, i 0, i 0, i 0x2010) p .R2'
  StrCpy ${RESULT} 0
  ${If} $R2 P<> 0
    System::Call 'gdi32::CreateCompatibleDC(p 0) p .R3'
    System::Call 'gdi32::SelectObject(p R3, p R2)'
    StrCpy ${RESULT} $R3
  ${EndIf}
!macroend

; Makes an empty bitmap with 24 bits for each pixel. Windows takes the fourth byte of a larger one for alpha,
; and would show parts of the frame as transparent.
!macro QUIREHUT_BITMAP WIDTH HEIGHT RESULT
  System::Call '*(i 40, i ${WIDTH}, i ${HEIGHT}, &i2 1, &i2 24, i 0, i 0, i 0, i 0, i 0, i 0) p .R2'
  System::Call 'gdi32::CreateDIBSection(p 0, p R2, i 0, p 0, p 0, i 0) p .R3'
  System::Free $R2
  StrCpy ${RESULT} $R3
!macroend

; Kept until the setup ends, because the last page uses them again.
Function LoadQuireHutScene
  InitPluginsDir
  !insertmacro QUIREHUT_LOAD back.bmp $SceneBack
  !insertmacro QUIREHUT_LOAD sprites.bmp $SceneSprites
  !insertmacro QUIREHUT_BITMAP ${SCENE_W} ${SCENE_H} $R4
  System::Call 'gdi32::CreateCompatibleDC(p 0) p .R3'
  System::Call 'gdi32::SelectObject(p R3, p R4)'
  StrCpy $SceneDraft $R3
  System::Call 'gdi32::CreateCompatibleDC(p 0) p .R3'
  System::Call 'gdi32::SetStretchBltMode(p R3, i ${HALFTONE})'
  StrCpy $SceneScreen $R3
FunctionEnd

; Prepares the picture of the page that is about to appear. Without one, $SceneControl is 0.
Function StartQuireHutScene
  ${If} $SceneDraft == ""
    Call LoadQuireHutScene
  ${EndIf}
  ; The picture is the first control of both pages. The page before can still be there, so look through all of them.
  StrCpy $SceneControl 0
  StrCpy $R2 0
  ${Do}
    FindWindow $R2 "#32770" "" $HWNDPARENT $R2
    ${If} $R2 P= 0
      ${ExitDo}
    ${EndIf}
    GetDlgItem $SceneControl $R2 1200
  ${LoopUntil} $SceneControl P<> 0
  ${If} $SceneBack P= 0
  ${OrIf} $SceneSprites P= 0
    StrCpy $SceneControl 0
  ${EndIf}
  ${If} $SceneControl P= 0
    Return
  ${EndIf}
  System::Call '*(i 0, i 0, i 0, i 0) p .R2'
  System::Call 'user32::GetClientRect(p $SceneControl, p R2)'
  System::Call '*$R2(i, i, i .R5, i .R6)'
  System::Free $R2
  StrCpy $SceneWidth $R5
  StrCpy $SceneHeight $R6
  ; A new one for each page, because the window can be on a screen with another scale by now.
  ${If} $SceneFrame P<> 0
    System::Call 'gdi32::DeleteObject(p $SceneFrame)'
  ${EndIf}
  !insertmacro QUIREHUT_BITMAP $SceneWidth $SceneHeight $SceneFrame
  ${If} $SceneFrame P= 0
    StrCpy $SceneControl 0
    Return
  ${EndIf}
  System::Call 'kernel32::GetTickCount() i .R2'
  StrCpy $SceneStart $R2
  ; Someone who turned off animations in Windows sees the end of the scene at once.
  StrCpy $R2 1
  System::Call 'user32::SystemParametersInfo(i ${SPI_GETCLIENTAREAANIMATION}, i 0, *i .R2, i 0)'
  ${If} $R2 = 0
    IntOp $SceneStart $SceneStart - ${SCENE_LENGTH}
  ${EndIf}
FunctionEnd

; Each page has a function that draws one frame, and stops its own timer after the last one.
!macro QUIREHUT_SCENE NAME
  Function Draw${NAME}Scene
    System::Store S
    System::Call 'kernel32::GetTickCount() i .R1'
    IntOp $R1 $R1 - $SceneStart
    ${If} $R1 >= ${SCENE_LENGTH}
    ${OrIf} $R1 < 0
      StrCpy $R1 ${SCENE_LENGTH}
      ${NSD_KillTimer} Draw${NAME}Scene
    ${EndIf}
    System::Call 'gdi32::BitBlt(p $SceneDraft, i 0, i 0, i ${SCENE_W}, i ${SCENE_H}, p $SceneBack, i 0, i 0, i 0x00CC0020)'
    !insertmacro QUIREHUT_SCENE_${NAME}
    System::Call 'gdi32::SelectObject(p $SceneScreen, p $SceneFrame) p .R2'
    System::Call 'gdi32::StretchBlt(p $SceneScreen, i 0, i 0, i $SceneWidth, i $SceneHeight, p $SceneDraft, i 0, i 0, i ${SCENE_W}, i ${SCENE_H}, i 0x00CC0020)'
    ; The control can only show a bitmap that no context holds.
    System::Call 'gdi32::SelectObject(p $SceneScreen, p R2)'
    SendMessage $SceneControl ${STM_SETIMAGE} ${IMAGE_BITMAP} $SceneFrame
    System::Store L
  FunctionEnd

  Function Show${NAME}Scene
    System::Store S
    Call StartQuireHutScene
    ${If} $SceneControl P<> 0
      ${NSD_CreateTimer} Draw${NAME}Scene 16
      Call Draw${NAME}Scene
    ${EndIf}
    System::Store L
  FunctionEnd
!macroend
!insertmacro QUIREHUT_SCENE WELCOME

; The first page follows these hooks in the script, and takes its settings from here.
!define MUI_PAGE_CUSTOMFUNCTION_SHOW ShowWELCOMEScene
!define MUI_WELCOMEPAGE_TITLE "Welcome to QuireHut"
!define MUI_WELCOMEPAGE_TEXT "One free app for everyday files.$\r$\n$\r$\nSetup installs QuireHut for your Windows account only. If QuireHut is already here, your settings and history stay.$\r$\n$\r$\nClose QuireHut before you continue.$\r$\n$\r$\n$_CLICK"

!macro NSIS_HOOK_PREFINISHPAGE
  !insertmacro QUIREHUT_SCENE FINISH
  !define MUI_PAGE_CUSTOMFUNCTION_SHOW ShowFINISHScene
  !define MUI_FINISHPAGE_TITLE "QuireHut is ready"
  !define MUI_FINISHPAGE_TEXT "Open it now, or later from the Start menu."
!macroend
