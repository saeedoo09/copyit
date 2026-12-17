; copyIT's additions to Tauri's NSIS installer.
;
; The right-click menu is written by copyIT itself (`--register`), so it uses
; the user's language and settings. Uninstalling always removes it.
; Settings and history are removed only when the user ticks Tauri's own
; "delete the application data" box on the uninstall page.

!macro NSIS_HOOK_POSTINSTALL
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --register'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --unregister'
  ; The same keys again, in case the program could not run.
  DeleteRegKey HKCU "Software\Classes\Directory\Background\shell\copyIT.paste"
  DeleteRegKey HKCU "Software\Classes\Directory\Background\shell\copyIT.move"
  DeleteRegKey HKCU "Software\Classes\Directory\shell\copyIT.paste"
  DeleteRegKey HKCU "Software\Classes\Directory\shell\copyIT.move"
  DeleteRegKey HKCU "Software\Classes\Directory\shell\copyIT.copyto"
  DeleteRegKey HKCU "Software\Classes\Directory\shell\copyIT.moveto"
  DeleteRegKey HKCU "Software\Classes\Drive\shell\copyIT.paste"
  DeleteRegKey HKCU "Software\Classes\Drive\shell\copyIT.move"
  DeleteRegKey HKCU "Software\Classes\*\shell\copyIT.copyto"
  DeleteRegKey HKCU "Software\Classes\*\shell\copyIT.moveto"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\RunOnce" "copyIT"
!macroend
