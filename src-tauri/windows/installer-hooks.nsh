; Tauri's built-in main executable check handles both the desktop and the new MCP
; processes. Stop only workers from this installation, including the former MCP
; helper on upgrades. Pass the path as data rather than interpolating it in code.
!macro StopTuldmiWorkers
  Push $0
  StrCpy $0 "$INSTDIR"
  System::Call 'kernel32::SetEnvironmentVariable(t "TULDMI_INSTALL_DIR", t r0) i.r0'
  ${If} $0 != 0
    nsExec::Exec '"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "Get-Process -Name tuldmi-mcp,tuldmi-speakers -ErrorAction SilentlyContinue | Where-Object { $$_.Path -and [IO.Path]::GetDirectoryName($$_.Path) -eq $$env:TULDMI_INSTALL_DIR } | Stop-Process -Force"'
    Pop $0
    System::Call 'kernel32::SetEnvironmentVariable(t "TULDMI_INSTALL_DIR", p 0)'
  ${EndIf}
  Pop $0
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro StopTuldmiWorkers
!macroend

!macro NSIS_HOOK_POSTINSTALL
  Delete "$INSTDIR\tuldmi-mcp.exe"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro StopTuldmiWorkers
!macroend
