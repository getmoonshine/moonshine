; Moonshine's installer (NSIS 3, Modern UI 2), built by make-installer.ps1:
;   /DVERSION=x /DPAYLOAD=dir /DICON=ico /DOUTFILE=exe /DUNINSTALL_FILES=nsh
; Per user, no administrator rights: the folder has to be one the player can
; write to, as the launcher downloads the runtimes into it.
Unicode True
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"

!define APP "Moonshine"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP}"
!define APP_KEY "Software\${APP}"

Name "${APP} ${VERSION}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\${APP}"
InstallDirRegKey HKCU "${APP_KEY}" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!define MUI_ABORTWARNING
!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_WELCOMEPAGE_TITLE "Install ${APP} ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "This puts ${APP} on your PC. You pick the folder on the next page.$\r$\n$\r$\nYou need your own copy of the game. It is not included.$\r$\n$\r$\nThe first time you open ${APP} it downloads a few files, so stay online.$\r$\n$\r$\nClose ${APP} and the game if they are open."
!define MUI_DIRECTORYPAGE_TEXT_TOP "Pick a folder for ${APP}. Program Files does not work: ${APP} downloads files into its own folder and Windows blocks that there."
!define MUI_FINISHPAGE_TITLE "${APP} is installed"
!define MUI_FINISHPAGE_TEXT "The first start of the game takes a long time: 30 minutes or more while it builds shaders for your graphics card, and longer on an older processor. It is not stuck. Leave it running.$\r$\n$\r$\nThis happens once, and again after you update your graphics driver."
!define MUI_FINISHPAGE_RUN "$INSTDIR\Moonshine.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open ${APP}"

!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE CheckFolder
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var Updating

; From the launcher's Update button: /S /UPDATE /D=folder. The launcher is still closing.
Function .onInit
  StrCpy $Updating 0
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    StrCpy $Updating 1
    StrCpy $2 0
    ${Do}
      ClearErrors
      FileOpen $3 "$INSTDIR\Moonshine.exe" a
      ${IfNot} ${Errors}
        FileClose $3
        ${ExitDo}
      ${EndIf}
      Sleep 500
      IntOp $2 $2 + 1
      ${If} $2 > 120
        MessageBox MB_OK|MB_ICONEXCLAMATION "${APP} was not updated because it is still open. Close it and try again."
        Abort
      ${EndIf}
    ${Loop}
  ${EndIf}
  ClearErrors
FunctionEnd

Function CheckFolder
  ; Whether a file can be written there, asked by writing one.
  StrCpy $2 0
  ${IfNot} ${FileExists} "$INSTDIR\*.*"
    StrCpy $2 1
  ${EndIf}
  ClearErrors
  CreateDirectory "$INSTDIR"
  FileOpen $0 "$INSTDIR\.moonshine-write-test" w
  ${If} ${Errors}
    MessageBox MB_OK|MB_ICONEXCLAMATION "Windows does not let ${APP} write to that folder. Pick another one, such as $LOCALAPPDATA\${APP} or a folder on another drive."
    Abort
  ${EndIf}
  FileClose $0
  Delete "$INSTDIR\.moonshine-write-test"
  ${If} $2 = 1
    RMDir "$INSTDIR"
  ${EndIf}
FunctionEnd

Section "Install" SecInstall
  SetOutPath "$INSTDIR"
  ; Runtimes, mods and settings already in the folder are left alone.
  File /r "${PAYLOAD}\*.*"
  WriteRegStr HKCU "${APP_KEY}" "InstallDir" "$INSTDIR"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  SectionGetSize ${SecInstall} $0
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\Moonshine.exe,0"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0
  CreateShortCut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\Moonshine.exe"
  CreateShortCut "$DESKTOP\${APP}.lnk" "$INSTDIR\Moonshine.exe"
  ; Windows 11 has the web view the launcher's window is made of. A few Windows 10 PCs do not.
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${If} $0 == ""
    ReadRegStr $0 HKCU "Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${EndIf}
  ${If} $0 == ""
  ${AndIf} $Updating = 0
    MessageBox MB_YESNO|MB_ICONINFORMATION "${APP}'s window needs Microsoft Edge WebView2, a free part of Windows that this PC does not have. Open Microsoft's download page?" /SD IDNO IDNO +2
    ExecShell "open" "https://developer.microsoft.com/microsoft-edge/webview2/#download"
  ${EndIf}
  ${If} $Updating = 1
    Exec '"$INSTDIR\Moonshine.exe"'
  ${EndIf}
SectionEnd

Section "Uninstall"
  Delete "$DESKTOP\${APP}.lnk"
  Delete "$SMPROGRAMS\${APP}.lnk"
  ; Only what the installer put there. Saves and settings lie elsewhere.
  !include "${UNINSTALL_FILES}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "${APP_KEY}"
SectionEnd
