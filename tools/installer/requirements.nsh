; Microsoft's Visual C++ runtime and WebView2. The installer does not carry them: where one is missing it asks,
; fetches Microsoft's own installer from Microsoft, and runs it only when it is signed by Microsoft.

!define VC_URL "https://aka.ms/vc14/vc_redist.x64.exe"
!define WEBVIEW_URL "https://go.microsoft.com/fwlink/p/?LinkId=2124703"
!define WEBVIEW_KEY "SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
; 14.44 is what the training AI was built with. Text recognition needs 14.40.
!ifndef VC_MINOR
  !define VC_MINOR 44
!endif
!define /math VC_OLDEST 14 * 65536
!define /redef /math VC_OLDEST ${VC_OLDEST} + ${VC_MINOR}

!macro NEED_VC_FILE NAME
  ClearErrors
  GetDLLVersion "$WINDIR\System32\${NAME}" $1 $2
  ${If} ${Errors}
  ${OrIf} $1 < ${VC_OLDEST}
    StrCpy $0 0
  ${EndIf}
!macroend

; $0 = 1 when present, like the next one.
Function HasVcRuntime
  StrCpy $0 1
  ${DisableX64FSRedirection}
  !insertmacro NEED_VC_FILE "msvcp140.dll"
  !insertmacro NEED_VC_FILE "msvcp140_1.dll"
  !insertmacro NEED_VC_FILE "vcruntime140.dll"
  !insertmacro NEED_VC_FILE "vcruntime140_1.dll"
  !insertmacro NEED_VC_FILE "vcomp140.dll"
  ${EnableX64FSRedirection}
FunctionEnd

Function HasWebView
  StrCpy $0 1
  ReadRegStr $1 HKLM "${WEBVIEW_KEY}" "pv"
  ${If} $1 == ""
  ${OrIf} $1 == "0.0.0.0"
    ReadRegStr $1 HKCU "${WEBVIEW_KEY}" "pv"
    ${If} $1 == ""
    ${OrIf} $1 == "0.0.0.0"
      StrCpy $0 0
    ${EndIf}
  ${EndIf}
FunctionEnd

; In: $3 address, $4 file name. Out: $0 = 1 when the file lies in $PLUGINSDIR and Microsoft signed it.
Function FetchFromMicrosoft
  ; Relative names, so that a user name with any characters does no harm.
  SetOutPath "$PLUGINSDIR"
  nsExec::ExecToStack '"$SYSDIR\curl.exe" -sSfL --proto =https --proto-redir =https --ssl-revoke-best-effort --retry 2 --connect-timeout 20 --max-time 900 --retry-max-time 900 --speed-limit 1024 --speed-time 30 -o $4 "$3"'
  Pop $0
  Pop $1
  ${If} $0 == 0
    ; Started from PowerShell 7, the installer inherits a module path in which Windows PowerShell finds no signature check.
    System::Call 'kernel32::SetEnvironmentVariableW(w "PSModulePath", p 0)'
    nsExec::ExecToStack `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "$$s = Get-AuthenticodeSignature .\$4; if ($$s.Status -eq 'Valid' -and $$s.SignerCertificate.Subject -match 'O=Microsoft Corporation,') { exit 0 }; exit 1"`
    Pop $0
    Pop $1
  ${EndIf}
  ${If} $0 == 0
    StrCpy $0 1
  ${Else}
    StrCpy $0 0
  ${EndIf}
FunctionEnd

!macro REQUIRE NAME HAS URL FILE ARGUMENTS WHY
  Call ${HAS}
  ${If} $0 = 0
    ${If} ${Cmd} `MessageBox MB_YESNO|MB_ICONQUESTION "${WHY}" /SD IDNO IDYES`
      DetailPrint "正在从微软下载 ${NAME}，请稍等……"
      StrCpy $3 "${URL}"
      StrCpy $4 "${FILE}"
      Call FetchFromMicrosoft
      ${If} $0 = 1
        DetailPrint "正在安装 ${NAME}……"
        ExecWait '"$PLUGINSDIR\${FILE}" ${ARGUMENTS}' $5
        ${If} $5 = 3010
          MessageBox MB_OK|MB_ICONINFORMATION "${NAME} 装好了，重启电脑以后才生效。" /SD IDOK
        ${EndIf}
      ${EndIf}
      Call ${HAS}
    ${EndIf}
    ${If} $0 = 0
    ${AndIf} ${Cmd} `MessageBox MB_YESNO|MB_ICONEXCLAMATION "${NAME} 还没有装好，装好之前软件不能正常使用。$\r$\n$\r$\n可以自己到微软的网站下载：$\r$\n${URL}$\r$\n$\r$\n现在用浏览器打开这个地址吗？" /SD IDNO IDYES`
      ExecShell "open" "${URL}"
    ${EndIf}
  ${EndIf}
!macroend

Function InstallRequirements
  !insertmacro REQUIRE "Visual C++ 运行库" HasVcRuntime "${VC_URL}" "vc_redist.x64.exe" "/install /passive /norestart" \
    "软件要用微软的 Visual C++ 运行库（x64），这台电脑没有装，或者版本太旧。$\r$\n$\r$\n现在从微软下载并安装吗？约 18 MB。安装时 Windows 会问是否允许更改，请点“是”。"
  !insertmacro REQUIRE "WebView2 运行时" HasWebView "${WEBVIEW_URL}" "MicrosoftEdgeWebview2Setup.exe" "/silent /install" \
    "软件的窗口要用微软的 WebView2 运行时，这台电脑没有装。$\r$\n$\r$\n现在从微软下载并安装吗？要下载一百多 MB，可能要等几分钟。"
FunctionEnd
