; The installer. tools/build_installer.py passes the names and writes FILES from the checked stage folder.
; It never looks for programs by name: a file counts as in use when Windows refuses to open it for writing.

Unicode true
SetCompressor /SOLID lzma
SetCompressorDictSize 64
; The same stage folder gives the same installer.
SetDateSave off
AllowSkipFiles off
RequestExecutionLevel user
ManifestDPIAware true
ManifestLongPathAware true

!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh
!include WinVer.nsh
!include x64.nsh
!include "${FILES}"

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${ID}"
!define DATA "$LOCALAPPDATA\${DATA_NAME}"
!define PROGRAM "CurrenStudio.exe"
!define SETTINGS "curren-studio.config.json"

Name "${PRODUCT}"
OutFile "${OUTPUT}"
BrandingText "${PRODUCT} ${VERSION}"
InstallDir "$LOCALAPPDATA\Programs\${PRODUCT}"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
VIProductVersion "${VERSION}.0"
VIFileVersion "${VERSION}.0"

Var Update
Var Restart
Var DeleteData
Var DeleteDataBox

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${__FILEDIR__}\sidebar.bmp"
!define MUI_ABORTWARNING

!define MUI_WELCOMEPAGE_TITLE "安装 ${PRODUCT} ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "国服赛马娘 U.A.F. 剧本的养成助手，配合 MuMu 模拟器使用。$\r$\n$\r$\n本软件免费开源。花钱买来的，请退款。$\r$\n$\r$\n这是玩家做的非官方同人软件，与游戏公司无关。自动操作可能违反游戏的用户协议，账号可能被处罚，请想清楚再用。$\r$\n$\r$\n不需要管理员权限。装过旧版的会直接更新，设置和记录都会保留。"
!insertmacro MUI_PAGE_WELCOME

!define MUI_DIRECTORYPAGE_TEXT_TOP "软件会装到下面的文件夹。设置和记录另外存放，不在这个文件夹里。"
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE LeaveFolderPage
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES

!define MUI_FINISHPAGE_TITLE "${PRODUCT} 装好了"
!define MUI_FINISHPAGE_TEXT "从开始菜单可以打开它。$\r$\n$\r$\n第一次打开时会下载协助卡、角色和技能的图片。"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${PROGRAM}"
!define MUI_FINISHPAGE_RUN_TEXT "现在打开 ${PRODUCT}"
; The second box of this page is meant for a readme. Here it makes the desktop shortcut.
!define MUI_FINISHPAGE_SHOWREADME ""
!define MUI_FINISHPAGE_SHOWREADME_TEXT "在桌面放一个图标"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION AddDesktopShortcut
!define MUI_PAGE_CUSTOMFUNCTION_SHOW ShowFinishPage
!insertmacro MUI_PAGE_FINISH

UninstPage custom un.ShowQuestion un.LeaveQuestion
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"
SetFont /LANG=${LANG_SIMPCHINESE} "Microsoft YaHei UI" 9

VIAddVersionKey /LANG=${LANG_SIMPCHINESE} "ProductName" "${PRODUCT}"
VIAddVersionKey /LANG=${LANG_SIMPCHINESE} "FileDescription" "${PRODUCT} 安装程序"
VIAddVersionKey /LANG=${LANG_SIMPCHINESE} "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_SIMPCHINESE} "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_SIMPCHINESE} "LegalCopyright" "GPL-3.0-only"

!include "${__FILEDIR__}\requirements.nsh"

; $0 becomes 1 when a program holds the file.
!macro CHECK_IN_USE PATH
  ${If} ${FileExists} "${PATH}"
    ClearErrors
    FileOpen $1 "${PATH}" a
    ${If} ${Errors}
      StrCpy $0 1
    ${Else}
      FileClose $1
    ${EndIf}
  ${EndIf}
!macroend

!macro WAIT_UNTIL_CLOSED UN
Function ${UN}WaitUntilClosed
  ${Do}
    StrCpy $0 0
    !insertmacro EACH_FILE CHECK_IN_USE
    ${If} $0 = 0
      Return
    ${EndIf}
  ${LoopWhile} ${Cmd} `MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${PRODUCT} 还开着，或者别的程序正在用它的文件。$\r$\n$\r$\n正在养成的话，请等这一局结束。窗口缩到了右下角的话，请右键那里的图标，点“退出”。关掉以后，再点“重试”。" /SD IDCANCEL IDRETRY`
  SetErrorLevel 2
  !if "${UN}" == ""
    Call OpenAgain
  !endif
  Quit
FunctionEnd
!macroend
!insertmacro WAIT_UNTIL_CLOSED ""
!insertmacro WAIT_UNTIL_CLOSED "un."

; Curren Studio starts the installer with /RESTART and closes itself. Whatever comes of the update, the player gets
; the program back.
Function OpenAgain
  ${If} $Restart == 1
    ClearErrors
    ${If} ${FileExists} "$INSTDIR\${PROGRAM}"
      SetOutPath "$INSTDIR"
      Exec '"$INSTDIR\${PROGRAM}"'
    ${Else}
      SetErrors
    ${EndIf}
    ${If} ${Errors}
      Call TellBroken
    ${EndIf}
  ${EndIf}
FunctionEnd

Function TellBroken
  MessageBox MB_OK|MB_ICONSTOP "更新没有装好，${PRODUCT} 打不开。可能是硬盘空间不够，或者文件被杀毒软件拦住了。设置和记录都还在。$\r$\n$\r$\n处理以后，再运行一次安装程序：$\r$\n$EXEPATH"
FunctionEnd

; Time for the program that started the update to close, and for what it started itself.
Function WaitForRestart
  IntOp $3 ${PATIENCE} * 4
  ${For} $2 1 $3
    StrCpy $0 0
    !insertmacro EACH_FILE CHECK_IN_USE
    ${If} $0 = 0
      Return
    ${EndIf}
    Sleep 250
  ${Next}
FunctionEnd

Function .onInstFailed
  ${If} $Restart == 1
    Call TellBroken
  ${EndIf}
FunctionEnd

Function .onInit
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/RESTART" $1
  ${IfNot} ${Errors}
    StrCpy $Restart 1
  ${EndIf}
  ${IfNot} ${AtLeastWin10}
  ${OrIfNot} ${IsNativeAMD64}
    MessageBox MB_OK|MB_ICONSTOP "${PRODUCT} 只能装在 64 位的 Windows 10 或 Windows 11 上。" /SD IDOK
    SetErrorLevel 3
    Quit
  ${EndIf}
FunctionEnd

; $0 = why the program cannot go into $INSTDIR, or empty.
Function CheckFolder
  StrCpy $0 ""
  StrLen $1 "${DATA}"
  StrCpy $2 "$INSTDIR\" $1
  StrCpy $3 "$INSTDIR\" 1 $1
  ${If} $2 == "${DATA}"
  ${AndIf} $3 == "\"
    StrCpy $0 "这个文件夹用来放设置和记录，软件要装在别的地方。请换一个文件夹。"
    Return
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\uninstall.exe"
    ; Our own folder is accepted without the program as well: a virus scanner may have taken it.
    ReadRegStr $1 HKCU "${UNINSTALL_KEY}" "InstallLocation"
    ${IfNot} ${FileExists} "$INSTDIR\${PROGRAM}"
    ${AndIf} $1 != $INSTDIR
      StrCpy $0 "这个文件夹里装着别的软件。请换一个文件夹。"
    ${EndIf}
    Return
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\${SETTINGS}"
    StrCpy $0 "这个文件夹里是解压版的 ${PRODUCT}，设置也在里面。请换一个新文件夹。$\r$\n$\r$\n想接着用原来的设置：装好以后先不要打开，把这里的 ${SETTINGS} 和 profiles、ledger、daily、skill_icons 文件夹（有哪个就复制哪个）复制到$\r$\n${DATA}"
  ${EndIf}
FunctionEnd

; In MB: the free KB of a large disk do not fit into a number here.
!macro NEED_SPACE FOLDER
  ${If} $0 == ""
    ${GetRoot} "${FOLDER}" $3
    ClearErrors
    ${DriveSpace} "$3\" "/D=F /S=M" $4
    IntOp $5 ${SIZE_KB} / 1024
    IntOp $5 $5 + 50
    ${IfNot} ${Errors}
    ${AndIf} $4 < $5
      StrCpy $0 "$3 盘剩下的空间不够，要留出 $5 MB。"
    ${EndIf}
  ${EndIf}
!macroend

; Leaves an existing folder as it was.
Function CheckWritable
  StrCpy $0 ""
  StrCpy $2 0
  ${IfNot} ${FileExists} "$INSTDIR\*.*"
    StrCpy $2 1
  ${EndIf}
  CreateDirectory "$INSTDIR"
  ClearErrors
  GetTempFileName $1 "$INSTDIR"
  ${If} ${Errors}
  ${OrIfNot} ${FileExists} "$1"
    StrCpy $0 "不能写入这个文件夹。请换一个，不要选 Program Files 这类要管理员权限的位置。"
  ${Else}
    Delete "$1"
  ${EndIf}
  ${If} $2 = 1
    RMDir "$INSTDIR"
  ${EndIf}
  ; Asked before the old version goes. The installer unpacks everything into the folder for temporary files first.
  !insertmacro NEED_SPACE "$INSTDIR"
  !insertmacro NEED_SPACE "$TEMP"
FunctionEnd

Function LeaveFolderPage
  Call CheckFolder
  ${If} $0 == ""
    Call CheckWritable
  ${EndIf}
  ${If} $0 != ""
    MessageBox MB_OK|MB_ICONEXCLAMATION "$0"
    Abort
  ${EndIf}
  Call WaitUntilClosed
FunctionEnd

; In: $6 folder of an installed version. It removes the files it brought and nothing else.
; A virus scanner that reads a program for a moment keeps it from being deleted, though not from being written to. Up to
; 0.1.3 the uninstaller had removed everything else by then, so it is asked again until the old version is gone.
Function RemoveVersion
  ${For} $7 1 12
    ExecWait '"$6\uninstall.exe" /S /UPDATE _?=$6' $0
    ${If} $0 = 0
      Return
    ${EndIf}
    Sleep 500
  ${Next}
  ${If} $0 <> 0
    MessageBox MB_OK|MB_ICONEXCLAMATION "旧版还开着，或者它的文件删不掉。请关掉 ${PRODUCT}，再运行一次安装程序。$\r$\n$\r$\n$6" /SD IDOK
    SetErrorLevel 2
    Call OpenAgain
    Quit
  ${EndIf}
FunctionEnd

Section
  ; First of all: a program that is opened again beside itself only says that it is already running.
  ${If} $Restart == 1
    Call WaitForRestart
  ${EndIf}
  ; A silent installation has not passed the folder page.
  ${If} ${Silent}
    Call CheckFolder
    ${If} $0 == ""
      Call CheckWritable
    ${EndIf}
    ${If} $0 != ""
      SetErrorLevel 4
      Call OpenAgain
      Quit
    ${EndIf}
  ${EndIf}
  Call WaitUntilClosed

  ReadRegStr $6 HKCU "${UNINSTALL_KEY}" "InstallLocation"
  ${If} $6 != ""
  ${AndIf} $6 != $INSTDIR
  ${AndIf} ${FileExists} "$6\${PROGRAM}"
  ${AndIf} ${FileExists} "$6\uninstall.exe"
    DetailPrint "正在移走旧位置的版本……"
    Call RemoveVersion
    Delete "$6\uninstall.exe"
    RMDir "$6"
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\uninstall.exe"
    DetailPrint "正在更新旧版……"
    StrCpy $6 $INSTDIR
    Call RemoveVersion
  ${EndIf}

  !insertmacro INSTALL_FILES
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateShortcut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\${PROGRAM}"
  ${If} ${FileExists} "$DESKTOP\${PRODUCT}.lnk"
    Call AddDesktopShortcut
  ${EndIf}
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\${PROGRAM}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "${PRODUCT}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "${REPOSITORY}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" ${SIZE_KB}
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1

  Call InstallRequirements
  SetOutPath "$INSTDIR"
  Call OpenAgain
SectionEnd

Function AddDesktopShortcut
  SetOutPath "$INSTDIR"
  CreateShortcut "$DESKTOP\${PRODUCT}.lnk" "$INSTDIR\${PROGRAM}"
FunctionEnd

; An update asks for the desktop icon only of those who have one.
Function ShowFinishPage
  ${If} $6 != ""
  ${AndIfNot} ${FileExists} "$DESKTOP\${PRODUCT}.lnk"
    SendMessage $mui.FinishPage.ShowReadme ${BM_SETCHECK} ${BST_UNCHECKED} 0
  ${EndIf}
FunctionEnd

Function un.onInit
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    StrCpy $Update 1
  ${EndIf}
FunctionEnd

Function un.ShowQuestion
  !insertmacro MUI_HEADER_TEXT "卸载 ${PRODUCT}" "只删除软件自己的文件，你放进去的文件会留下。"
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateLabel} 0 0 100% 24u "将要从这里删除软件：$\r$\n$INSTDIR"
  Pop $0
  ${NSD_CreateLabel} 0 34u 100% 36u "设置、方案、养成记录和下载的图片会留在这里，以后重装可以接着用：$\r$\n${DATA}"
  Pop $0
  ${NSD_CreateCheckbox} 0 76u 100% 12u "这些也一起删除，删掉以后找不回来"
  Pop $DeleteDataBox
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:卸载(&U)"
  nsDialogs::Show
FunctionEnd

Function un.LeaveQuestion
  ${NSD_GetState} $DeleteDataBox $DeleteData
FunctionEnd

Section Uninstall
  Call un.WaitUntilClosed
  ; The program goes first. If it cannot be deleted, everything else stays and it still works.
  Delete "$INSTDIR\${PROGRAM}"
  ${If} ${FileExists} "$INSTDIR\${PROGRAM}"
    SetErrorLevel 2
    MessageBox MB_OK|MB_ICONEXCLAMATION "软件的文件删不掉。请重启电脑再试一次。" /SD IDOK
    Quit
  ${EndIf}
  !insertmacro REMOVE_FILES
  ${If} $Update == 1
    Return
  ${EndIf}
  Delete "$INSTDIR\uninstall.exe"
  SetOutPath "$TEMP"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${PRODUCT}.lnk"
  Delete "$DESKTOP\${PRODUCT}.lnk"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  ${If} ${FileExists} "$INSTDIR\*.*"
    DetailPrint "你自己放的文件还在：$INSTDIR"
  ${EndIf}

  ${If} $DeleteData == ${BST_CHECKED}
    ; Another copy of the program may be using the same settings.
    StrCpy $0 0
    !insertmacro CHECK_IN_USE "${DATA}\desktop.lock"
    ${If} $0 = 1
      MessageBox MB_OK|MB_ICONEXCLAMATION "另一个 ${PRODUCT} 还开着，设置和记录没有删除。关掉它以后，可以自己删掉这个文件夹：$\r$\n${DATA}" /SD IDOK
    ${Else}
      ; Not RMDir /r: it goes through a link and empties the folder on the other side. rd removes only the link.
      nsExec::Exec '"$SYSDIR\cmd.exe" /D /C rd /S /Q "${DATA}"'
      Pop $0
      nsExec::Exec '"$SYSDIR\cmd.exe" /D /C rd /S /Q "$LOCALAPPDATA\${ID}"'
      Pop $0
    ${EndIf}
  ${EndIf}
SectionEnd
