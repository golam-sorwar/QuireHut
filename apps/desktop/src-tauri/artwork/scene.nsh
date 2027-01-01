; Written by scripts/installer-art.py. Each line: place, size, row in sprites.bmp, start, length, way and kind.
!macro QUIREHUT_SCENE_WELCOME
  !insertmacro QUIREHUT_SPRITE 60 263 268 338 0 0 1500 0 92 in
  !insertmacro QUIREHUT_SPRITE 0 460 328 168 338 0 0 0 0 still
  !insertmacro QUIREHUT_SPRITE 31 397 87 107 506 900 900 0 168 in
  !insertmacro QUIREHUT_SPRITE 202 410 105 86 613 1040 900 0 168 in
  !insertmacro QUIREHUT_SPRITE 105 374 117 124 699 1180 900 0 168 in
  !insertmacro QUIREHUT_SPRITE 0 501 328 127 823 0 0 0 0 still
  !insertmacro QUIREHUT_SPRITE 0 558 328 70 950 0 0 0 0 still
  !insertmacro QUIREHUT_SPRITE 65 304 199 48 1020 0 0 0 0 still
  !insertmacro QUIREHUT_SPRITE 63 88 106 110 1068 150 750 -124 -88 in
  !insertmacro QUIREHUT_SPRITE 149 88 106 110 1178 260 750 124 -88 in
  !insertmacro QUIREHUT_SPRITE 63 180 106 109 1288 370 750 -124 104 in
  !insertmacro QUIREHUT_SPRITE 139 180 122 114 1397 480 750 132 120 in
!macroend
!macro QUIREHUT_SCENE_FINISH
  !insertmacro QUIREHUT_SPRITE 60 263 268 338 0 0 0 0 0 still
  !insertmacro QUIREHUT_SPRITE 0 460 328 168 338 0 0 0 0 still
  !insertmacro QUIREHUT_SPRITE 31 397 87 107 506 150 750 88 -232 out
  !insertmacro QUIREHUT_SPRITE 202 410 105 86 613 280 750 -90 -236 out
  !insertmacro QUIREHUT_SPRITE 105 374 117 124 699 410 750 0 -218 out
  !insertmacro QUIREHUT_SPRITE 0 501 328 127 823 0 0 0 0 still
  !insertmacro QUIREHUT_SPRITE 0 558 328 70 950 0 0 0 0 still
  !insertmacro QUIREHUT_SPRITE 65 304 199 48 1020 0 0 0 0 still
  !insertmacro QUIREHUT_SPRITE 63 88 106 110 1068 0 0 0 0 still
  !insertmacro QUIREHUT_SPRITE 149 88 106 110 1178 0 0 0 0 still
  !insertmacro QUIREHUT_SPRITE 63 180 106 109 1288 0 0 0 0 still
  !insertmacro QUIREHUT_SPRITE 139 180 122 114 1397 0 0 0 0 still
  !insertmacro QUIREHUT_SPRITE 191 215 82 83 1511 1150 450 0 32 in
!macroend
