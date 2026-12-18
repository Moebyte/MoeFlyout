!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $UpdateMode <> 1
    ; Clean up HKCU Run auto-start entry on full uninstall (preserved during in-place upgrades)
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "MoeFlyout"
    ${If} $DeleteAppDataCheckboxState = 1
      SetShellVarContext current
      RMDir /r "$APPDATA\MoeFlyout"
    ${EndIf}
  ${EndIf}
!macroend
