; copyIT's additions to Tauri's NSIS installer.
;
; The right-click menu is written by copyIT itself (`--register`), so it uses
; the user's language and settings. Uninstalling always removes it.
; Settings and history are removed only when the user ticks Tauri's own
; "delete the application data" box on the uninstall page.
;
; Signed builds also carry the Windows 11 menu: copyit_shell.dll and the
; sparse package copyit-shell.msix that registers it with Explorer. Explorer
; keeps the DLL loaded, so an old one is moved aside instead of overwritten.

!macro NSIS_HOOK_PREINSTALL
  ${If} ${FileExists} "$INSTDIR\copyit_shell.dll"
    Delete "$INSTDIR\copyit_shell.dll.old"
    Rename "$INSTDIR\copyit_shell.dll" "$INSTDIR\copyit_shell.dll.old"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --register'
  ${If} ${FileExists} "$INSTDIR\copyit-shell.msix"
    ; Pass the paths through the environment so PowerShell never parses them
    ; (a folder containing $ or a backtick must not become part of the script).
    System::Call 'Kernel32::SetEnvironmentVariable(t "COPYIT_MSIX", t "$INSTDIR\copyit-shell.msix") i'
    System::Call 'Kernel32::SetEnvironmentVariable(t "COPYIT_INSTDIR", t "$INSTDIR") i'
    nsExec::Exec 'powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "Add-AppxPackage -Path (Get-Item -LiteralPath Env:COPYIT_MSIX).Value -ExternalLocation (Get-Item -LiteralPath Env:COPYIT_INSTDIR).Value"'
    Pop $0
    ${If} $0 != 0
      DetailPrint "copyIT: could not register the Windows 11 context menu (PowerShell exit code $0)."
    ${EndIf}
  ${EndIf}
  Delete /REBOOTOK "$INSTDIR\copyit_shell.dll.old"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --unregister'
  nsExec::Exec 'powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "Get-AppxPackage -Name copyIT.ShellMenu | Remove-AppxPackage"'
  Pop $0
  ${If} $0 != 0
    DetailPrint "copyIT: could not remove the Windows 11 context menu (PowerShell exit code $0)."
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\copyit_shell.dll"
    Delete "$INSTDIR\copyit_shell.dll.old"
    Rename "$INSTDIR\copyit_shell.dll" "$INSTDIR\copyit_shell.dll.old"
    Delete /REBOOTOK "$INSTDIR\copyit_shell.dll.old"
  ${EndIf}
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

!macro NSIS_HOOK_POSTUNINSTALL
  RMDir /REBOOTOK "$INSTDIR"
!macroend
