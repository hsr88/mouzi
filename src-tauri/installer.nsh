!include LogicLib.nsh
!include nsDialogs.nsh
!include /CHARSET=UTF8 "${__FILEDIR__}\installer-explorer-languages.nsh"

!define MOUZI_EXPLORER_STATE "Software\cc.mouzi.app\Installer"
!define MOUZI_EXPLORER_REGISTRATION "Software\Classes\CLSID\{e49e4d44-6f7a-4c62-9aa4-91ad154f4156}\InprocServer32"
!define MOUZI_EXPLORER_SOURCE "${__FILEDIR__}\..\src-explorer-extension"
!define MOUZI_EXPLORER_RELEASE "${MOUZI_EXPLORER_SOURCE}\bin\Release\net10.0-windows\win-x64"

Var MouziExplorerChoice
Var MouziExplorerCheckbox
Var MouziExplorerInteractive
Var MouziExplorerPowerShell
Var MouziExplorerResult
Var MouziExplorerOutput
Var MouziExplorerOutDir

; The installer template places this page after its maintenance dialog.
!macro MOUZI_EXPLORER_COMPONENTS_PAGE
  Page custom MouziExplorerPageShow MouziExplorerPageLeave
!macroend

Function MouziExplorerReadChoice
  SetRegView 64
  ClearErrors
  ReadRegDWORD $MouziExplorerChoice HKCU "${MOUZI_EXPLORER_STATE}" "ExplorerExtension"
  ${If} ${Errors}
    StrCpy $MouziExplorerChoice ""
    ClearErrors
  ${EndIf}
FunctionEnd

Function MouziExplorerPageShow
  ${GetOptions} $CMDLINE "/P" $0
  ${IfNot} ${Errors}
    Abort
  ${EndIf}
  ${GetOptions} $CMDLINE "/UPDATE" $0
  ${IfNot} ${Errors}
    Abort
  ${EndIf}

  ${If} $MouziExplorerChoice == ""
    StrCpy $MouziExplorerChoice 0
  ${EndIf}

  StrCpy $MouziExplorerInteractive "-Interactive"
  !insertmacro MUI_HEADER_TEXT "$(MouziExplorerTitle)" "$(MouziExplorerSubtitle)"
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  ${If} $(^RTL) == 1
    nsDialogs::SetRTL $(^RTL)
  ${EndIf}
  ${NSD_CreateCheckbox} 0 12u 100% 14u "$(MouziExplorerInstallCheckbox)"
  Pop $MouziExplorerCheckbox
  ${NSD_SetState} $MouziExplorerCheckbox $MouziExplorerChoice
  ${NSD_CreateLabel} 0 36u 100% 68u "$(MouziExplorerDescription)"
  Pop $0
  nsDialogs::Show
FunctionEnd

Function MouziExplorerPageLeave
  ${NSD_GetState} $MouziExplorerCheckbox $MouziExplorerChoice
FunctionEnd

!macro MouziExplorerExtract IncludeReleaseFiles
  InitPluginsDir
  StrCpy $MouziExplorerOutDir $OUTDIR
  SetOutPath "$PLUGINSDIR\MouziExplorer"
  File "${MOUZI_EXPLORER_SOURCE}\install.ps1"
  File "${MOUZI_EXPLORER_SOURCE}\explorer-shell.ps1"
  !if "${IncludeReleaseFiles}" == "yes"
    File "${MOUZI_EXPLORER_RELEASE}\Mouzi.ExplorerExtension.comhost.dll"
    File "${MOUZI_EXPLORER_RELEASE}\Mouzi.ExplorerExtension.dll"
    File "${MOUZI_EXPLORER_RELEASE}\Mouzi.ExplorerExtension.deps.json"
    File "${MOUZI_EXPLORER_RELEASE}\Mouzi.ExplorerExtension.runtimeconfig.json"
  !endif
  SetOutPath "$MouziExplorerOutDir"
  StrCpy $MouziExplorerPowerShell "$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe"
  IfFileExists "$MouziExplorerPowerShell" +2 0
    StrCpy $MouziExplorerPowerShell "$SYSDIR\WindowsPowerShell\v1.0\powershell.exe"
!macroend

!macro MouziExplorerRun Action ExtraArguments
  nsExec::ExecToStack '"$MouziExplorerPowerShell" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\MouziExplorer\install.ps1" -Action ${Action} -InstallDirectory "$INSTDIR" ${ExtraArguments}'
  Pop $MouziExplorerResult
  Pop $MouziExplorerOutput
  DetailPrint "$MouziExplorerOutput"
!macroend

!macro MouziExplorerOfferRestart
  ${If} $MouziExplorerResult == 10
  ${AndIf} $MouziExplorerInteractive == "-Interactive"
    MessageBox MB_YESNO|MB_ICONQUESTION "Restart Windows Explorer now to unload the previous Mouzi extension? Open Explorer windows will close." /SD IDNO IDNO mouzi_explorer_restart_done
    !insertmacro MouziExplorerRun Restart ""
    ${If} $MouziExplorerResult != 0
      MessageBox MB_OK|MB_ICONEXCLAMATION "Explorer could not be restarted. Please sign out or restart Explorer when convenient." /SD IDOK
    ${EndIf}
  ${EndIf}
  mouzi_explorer_restart_done:
!macroend

!macro NSIS_HOOK_PREINSTALL
  ; Attempt to close a running Mouzi instance gracefully before installing.
  ; First try a soft terminate, wait a moment, then force-kill if still running.
  ExecWait '"$SYSDIR\taskkill.exe" /IM mouzi.exe /T' $0
  Sleep 500
  ExecWait '"$SYSDIR\taskkill.exe" /F /IM mouzi.exe /T' $0
!macroend

!macro NSIS_HOOK_POSTINSTALL
  SetRegView 64
  ; Passive/silent updates keep the previous choice; installations predating
  ; this option require an interactive opt-in.
  ${If} $MouziExplorerChoice == ""
    StrCpy $MouziExplorerChoice 0
  ${EndIf}

  ${If} $MouziExplorerChoice == 1
    DetailPrint "Installing the Explorer extension..."
    !insertmacro MouziExplorerExtract yes
    !insertmacro MouziExplorerRun Install '-Version "${VERSION}" $MouziExplorerInteractive'
  ${Else}
    !insertmacro MouziExplorerExtract no
    !insertmacro MouziExplorerRun Remove ""
  ${EndIf}
  WriteRegDWORD HKCU "${MOUZI_EXPLORER_STATE}" "ExplorerExtension" $MouziExplorerChoice

  ${If} $MouziExplorerResult == 20
    DetailPrint ".NET 10 Desktop Runtime is unavailable; the Explorer extension could not be installed."
    ${If} $MouziExplorerInteractive == "-Interactive"
      MessageBox MB_OK|MB_ICONEXCLAMATION "Mouzi was installed. To install the Explorer extension, install the .NET 10 Desktop Runtime (x64) and run this installer again." /SD IDOK
    ${EndIf}
  ${ElseIf} $MouziExplorerResult != 0
  ${AndIf} $MouziExplorerResult != 10
    DetailPrint "The Explorer extension could not be configured."
    ${If} $MouziExplorerInteractive == "-Interactive"
      MessageBox MB_OK|MB_ICONEXCLAMATION "Mouzi was installed, but the Explorer extension could not be configured. Please run the installer again to retry." /SD IDOK
    ${EndIf}
  ${EndIf}
  !insertmacro MouziExplorerOfferRestart
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegKey HKCU "Software\Classes\Directory\shell\Mouzi"
  ; Tauri's updater can invoke the previous uninstaller with /UPDATE. Leave
  ; the active registration and saved choice in place until the new install.
  ${If} $UpdateMode != 1
    SetRegView 64
    ; The saved checkbox choice can also be present after a failed install.
    ReadRegStr $0 HKCU "${MOUZI_EXPLORER_REGISTRATION}" ""
    ClearErrors
    StrCpy $1 "$INSTDIR\explorer-extension\"
    StrLen $2 $1
    StrCpy $0 $0 $2

    StrCpy $MouziExplorerResult 0
    ${If} ${FileExists} "$1*.*"
    ${OrIf} $0 == $1
      StrCpy $MouziExplorerInteractive ""
      ${If} $PassiveMode != 1
      ${AndIfNot} ${Silent}
        StrCpy $MouziExplorerInteractive "-Interactive"
      ${EndIf}
      !insertmacro MouziExplorerExtract no
      !insertmacro MouziExplorerRun Remove ""
      ${If} $MouziExplorerResult != 0
      ${AndIf} $MouziExplorerResult != 10
        Abort "Could not unregister the Explorer extension."
      ${EndIf}
    ${EndIf}

    DeleteRegValue HKCU "${MOUZI_EXPLORER_STATE}" "ExplorerExtension"
    DeleteRegKey /ifempty HKCU "${MOUZI_EXPLORER_STATE}"
    !insertmacro MouziExplorerOfferRestart
  ${EndIf}
!macroend
