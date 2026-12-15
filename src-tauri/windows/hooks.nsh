; Winland installer hooks (NSIS), see bundle.windows.nsis.installerHooks.

!macro NSIS_HOOK_POSTINSTALL
  ; Emergency shortcut: brings the Windows taskbar back if the shell was killed.
  CreateShortCut "$DESKTOP\Restore Windows taskbar.lnk" "$INSTDIR\winland.exe" "--restore-taskbar" "$INSTDIR\winland.exe" 0
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Stop the shell and restore the Windows taskbar before files are removed.
  nsExec::Exec 'taskkill /F /IM winland.exe'
  Sleep 600
  nsExec::Exec '"$INSTDIR\winland.exe" --restore-taskbar'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  Delete "$DESKTOP\Restore Windows taskbar.lnk"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Winland"
!macroend
