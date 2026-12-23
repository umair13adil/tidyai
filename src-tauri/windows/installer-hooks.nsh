; Adds "Open in TidyAI" to the menu that File Explorer shows for a folder. On
; Windows 11 it is under "Show more options". Only for the user who installs.

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr SHCTX "Software\Classes\Directory\shell\TidyAI" "" "Open in TidyAI"
  WriteRegStr SHCTX "Software\Classes\Directory\shell\TidyAI" "Icon" "$INSTDIR\${MAINBINARYNAME}.exe"
  WriteRegStr SHCTX "Software\Classes\Directory\shell\TidyAI\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegKey SHCTX "Software\Classes\Directory\shell\TidyAI"
!macroend
