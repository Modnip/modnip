; Runs before the app's files are removed: take down every mod link the app made in
; game folders. Only links it recorded are removed; real folders are never touched.
!macro NSIS_HOOK_PREUNINSTALL
  ExecWait '"$INSTDIR\modnip.exe" --remove-links'
!macroend
