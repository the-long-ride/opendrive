!include "LogicLib.nsh"
!include "Sections.nsh"
!include "WinMessages.nsh"
!include "nsDialogs.nsh"
!include "MUI2.nsh"
!define APPNAME "OpenDrive"
!ifndef RUN_KEY
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!endif
!ifndef UNINSTALL_KEY
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenDrive"
!endif
!define STARTUP_PREFERENCE "StartAtSignIn"
!define START_COMMAND '"$INSTDIR\opendrive.exe"'
!macro RemoveStartupForInstall
  ReadRegStr $0 HKCU "${RUN_KEY}" "OpenDrive"
  ${If} $0 == '${START_COMMAND}'
    DeleteRegValue HKCU "${RUN_KEY}" "OpenDrive"
  ${EndIf}
!macroend
!ifndef MENU_ROOT
!define MENU_ROOT "$SMPROGRAMS"
!endif
!ifndef DESKTOP_ROOT
!define DESKTOP_ROOT "$DESKTOP"
!endif
Name "${APPNAME} ${VERSION}"
OutFile "${OUTPUT_PATH}"
!define MUI_ICON "docs\assets\opendrive.ico"
!define MUI_UNICON "docs\assets\opendrive.ico"
InstallDir "$LOCALAPPDATA\OpenDrive"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
RequestExecutionLevel user
Var DesktopShortcutCheckbox
Var StartAtSignInCheckbox
!define MUI_FINISHPAGE_RUN "$INSTDIR\opendrive.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open OpenDrive"
!insertmacro MUI_PAGE_DIRECTORY
Page custom InstallOptionsPage
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
UninstallText "Clear data removes downloaded caches and avatars. Full cleanup also removes settings, credentials, pending uploads, managed agent integrations, and OpenDrive environment variables. Files in your sync folders are kept."
UninstPage uninstConfirm
UninstPage components
UninstPage instfiles
!insertmacro MUI_LANGUAGE "English"
Section "-Install" InstallApp
  IfFileExists "$INSTDIR\opendrive.exe" 0 copy_app
  InitPluginsDir
  SetOutPath "$PLUGINSDIR"
  File /oname=Stop-OpenDrive.ps1 "scripts\windows\stop-opendrive.ps1"
  IfSilent stop_installed
  nsExec::ExecToLog /TIMEOUT=8000 '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\Stop-OpenDrive.ps1" -TargetPath "$INSTDIR\opendrive.exe" -CheckOnly'
  Pop $R0
  StrCmp $R0 "0" copy_app
  StrCmp $R0 "2" 0 wait_for_close
  MessageBox MB_YESNOCANCEL|MB_ICONQUESTION|MB_DEFBUTTON2 "OpenDrive or one of its MCP sessions is running from this installation.$\r$\n$\r$\nYes: let Setup close the running processes. Setup may force them to stop.$\r$\nNo: close them yourself, then continue.$\r$\nCancel: exit Setup." IDYES stop_installed IDNO wait_for_close
  Goto cancel_upgrade
stop_installed:
  DetailPrint "Closing the previous OpenDrive installation..."
  nsExec::ExecToLog /TIMEOUT=8000 '"$WINDIR\Sysnative\WindowsPowerShell\v1.0\powershell.exe" -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "$PLUGINSDIR\Stop-OpenDrive.ps1" -TargetPath "$INSTDIR\opendrive.exe"'
  Pop $R0
  StrCmp $R0 "0" copy_app
wait_for_close:
  IfSilent cancel_upgrade
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Close OpenDrive from the system tray and stop its MCP sessions. You can end the remaining OpenDrive processes in Task Manager.$\r$\n$\r$\nSelect Retry to continue installing." IDRETRY copy_app
  Goto cancel_upgrade
copy_app:
  DetailPrint "Installing OpenDrive files..."
  SetOutPath "$INSTDIR"
  ClearErrors
  SetOverwrite try
  File /oname=opendrive.exe "${APP_BINARY}"
  SetOverwrite on
  IfErrors 0 app_copy_done
  IfSilent cancel_upgrade
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Setup could not replace OpenDrive. If it is still running, close it and its MCP sessions or end the processes in Task Manager. Check that the installation folder is writable, then select Retry." IDRETRY copy_app
cancel_upgrade:
  SetErrorLevel 1
  Quit
app_copy_done:
  File "README.md"
  File "PRIVACY.md"
  File /oname=NotoSansCJK-OFL.txt "crates\opendrive-app\assets\fonts\OFL.txt"
  File /oname=NotoSansCJK-README.txt "crates\opendrive-app\assets\fonts\README.txt"
  ClearErrors
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APPNAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "the-long-ride"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" '"$INSTDIR\opendrive.exe",0'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  SectionGetSize ${InstallApp} $R0
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $R0
  ${If} ${Errors}
    MessageBox MB_OK|MB_ICONEXCLAMATION "OpenDrive could not register its uninstaller with Windows." /SD IDOK
    SetErrorLevel 1
    Quit
  ${EndIf}
  CreateDirectory "${MENU_ROOT}\OpenDrive"
  CreateShortCut "${MENU_ROOT}\OpenDrive\OpenDrive.lnk" "$INSTDIR\opendrive.exe"
  CreateShortCut "${MENU_ROOT}\OpenDrive\Uninstall.lnk" "$INSTDIR\Uninstall.exe"
SectionEnd
Section /o "-Desktop shortcut" CreateDesktopShortcut
  CreateShortCut "${DESKTOP_ROOT}\OpenDrive.lnk" "$INSTDIR\opendrive.exe"
SectionEnd
Section "-Start at sign-in" StartAtSignIn
  WriteRegStr HKCU "${RUN_KEY}" "OpenDrive" '${START_COMMAND}'
SectionEnd
Section "-Apply startup choice"
  ClearErrors
  ${Unless} ${SectionIsSelected} ${StartAtSignIn}
    !insertmacro RemoveStartupForInstall
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "${STARTUP_PREFERENCE}" 0
  ${Else}
    WriteRegDWORD HKCU "${UNINSTALL_KEY}" "${STARTUP_PREFERENCE}" 1
  ${EndUnless}
SectionEnd
Function InstallOptionsPage
  !insertmacro MUI_HEADER_TEXT "Installation options" "Choose how to access OpenDrive on this device."
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == "error"
    Abort
  ${EndIf}

  ${NSD_CreateCheckbox} 0 10u 100% 14u "Create a &desktop shortcut"
  Pop $DesktopShortcutCheckbox
  ${NSD_CreateLabel} 12u 27u -2u 19u "Add an OpenDrive shortcut to your desktop."
  Pop $0

  ${NSD_CreateCheckbox} 0 55u 100% 14u "Start OpenDrive at &sign-in"
  Pop $StartAtSignInCheckbox
  ${NSD_CreateLabel} 12u 72u -2u 19u "Open OpenDrive automatically when you sign in to Windows."
  Pop $0

  ${If} ${SectionIsSelected} ${CreateDesktopShortcut}
    ${NSD_Check} $DesktopShortcutCheckbox
  ${EndIf}
  ${If} ${SectionIsSelected} ${StartAtSignIn}
    ${NSD_Check} $StartAtSignInCheckbox
  ${EndIf}
  ${NSD_OnClick} $DesktopShortcutCheckbox SaveInstallOptions
  ${NSD_OnClick} $StartAtSignInCheckbox SaveInstallOptions
  nsDialogs::Show
FunctionEnd
Function SaveInstallOptions
  Pop $0
  ${NSD_GetState} $DesktopShortcutCheckbox $0
  ${If} $0 == ${BST_CHECKED}
    !insertmacro SelectSection ${CreateDesktopShortcut}
  ${Else}
    !insertmacro UnselectSection ${CreateDesktopShortcut}
  ${EndIf}
  ${NSD_GetState} $StartAtSignInCheckbox $0
  ${If} $0 == ${BST_CHECKED}
    !insertmacro SelectSection ${StartAtSignIn}
  ${Else}
    !insertmacro UnselectSection ${StartAtSignIn}
  ${EndIf}
FunctionEnd
Function .onInit
  ClearErrors
  ReadRegDWORD $R0 HKCU "${UNINSTALL_KEY}" "${STARTUP_PREFERENCE}"
  ${IfNot} ${Errors}
  ${AndIf} $R0 == 0
    !insertmacro UnselectSection ${StartAtSignIn}
  ${EndIf}
FunctionEnd
Section /o "un.Clear data" un.ClearData
SectionEnd
Section /o "un.Clear all OpenDrive data" un.ClearAll
SectionEnd
Section "un.-Uninstall"
  SectionIn RO
  StrCpy $1 "none"
  ${If} ${SectionIsSelected} ${un.ClearAll}
    StrCpy $1 "all"
  ${ElseIf} ${SectionIsSelected} ${un.ClearData}
    StrCpy $1 "common"
  ${EndIf}
  ${If} $1 == "none"
  ${AndIfNot} ${FileExists} "$INSTDIR\opendrive.exe"
    Goto uninstall_files
  ${EndIf}
  ClearErrors
  ExecWait '"$INSTDIR\opendrive.exe" --uninstall-cleanup $1' $2
  ${If} ${Errors}
  ${OrIf} $2 != 0
    ${If} $1 == "none"
      MessageBox MB_YESNO|MB_ICONEXCLAMATION "OpenDrive could not run its uninstall helper. Continue removing the application files?" /SD IDNO IDYES uninstall_files
    ${Else}
      MessageBox MB_OK|MB_ICONEXCLAMATION "OpenDrive could not finish the selected cleanup. Close OpenDrive and its agents and check their configuration files for errors. You can also rerun uninstall without data cleanup." /SD IDOK
    ${EndIf}
    SetErrorLevel 1
    Quit
  ${EndIf}
  ${If} $1 == "all"
    SendMessage ${HWND_BROADCAST} ${WM_SETTINGCHANGE} 0 "STR:Environment" /TIMEOUT=1000
  ${EndIf}
uninstall_files:
  Delete "$INSTDIR\opendrive.exe"
  ${If} ${FileExists} "$INSTDIR\opendrive.exe"
    MessageBox MB_OK|MB_ICONEXCLAMATION "OpenDrive is still in use. Close it, then run the uninstaller again." /SD IDOK
    SetErrorLevel 1
    Quit
  ${EndIf}
  !insertmacro RemoveStartupForInstall
  Delete "${DESKTOP_ROOT}\OpenDrive.lnk"
  Delete "${MENU_ROOT}\OpenDrive\OpenDrive.lnk"
  Delete "${MENU_ROOT}\OpenDrive\Uninstall.lnk"
  RMDir "${MENU_ROOT}\OpenDrive"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\PRIVACY.md"
  Delete "$INSTDIR\NotoSansCJK-OFL.txt"
  Delete "$INSTDIR\NotoSansCJK-README.txt"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
SectionEnd
