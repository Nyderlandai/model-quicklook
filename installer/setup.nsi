Unicode true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "WinVer.nsh"
!include "x64.nsh"

!define APP_NAME "模型快览"
!define APP_FILE "model-preview.exe"
!define UNINSTALL_FILE "ModelQuicklook-Uninstall.exe"
!define APP_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\ModelQuicklook"
!define THUMB_DLL "model-preview-thumbnail-${APP_VERSION}.dll"

Name "${APP_NAME}"
OutFile "${SETUP_OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\ModelQuicklook"
VIProductVersion "${APP_VERSION}.0"
VIAddVersionKey /LANG=2052 "FileDescription" "${APP_NAME} 安装程序"
VIAddVersionKey /LANG=2052 "ProductName" "${APP_NAME}"
VIAddVersionKey /LANG=2052 "FileVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=2052 "LegalCopyright" ""

!define MUI_ICON "..\assets\model-quicklook.ico"
!define MUI_UNICON "..\assets\model-quicklook.ico"
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipExistingDirectoryPage
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_FILE}"
!define MUI_FINISHPAGE_RUN_NOTCHECKED
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "SimpChinese"

Var ExistingInstall

Function .onInit
    ${IfNot} ${AtLeastWin10}
    ${OrIfNot} ${RunningX64}
        MessageBox MB_OK|MB_ICONSTOP "模型快览需要支持 x64 应用的 64 位 Windows 10 或更新版本。"
        Abort
    ${EndIf}
    SetShellVarContext current
    SetRegView 64
    ReadRegStr $ExistingInstall HKCU "${APP_KEY}" "InstallLocation"
    ${If} $ExistingInstall != ""
        StrCpy $INSTDIR $ExistingInstall
    ${EndIf}
FunctionEnd

Function SkipExistingDirectoryPage
    ${If} $ExistingInstall != ""
        Abort
    ${EndIf}
FunctionEnd

Section "模型快览（必需）"
    SectionIn RO
    ${If} $ExistingInstall == ""
    ${AndIf} ${FileExists} "$INSTDIR\${APP_FILE}"
        SetErrorLevel 1
        Abort "所选目录已有同名程序，请选择另一个安装目录。"
    ${EndIf}
    ${If} $ExistingInstall == ""
    ${AndIf} ${FileExists} "$INSTDIR\${UNINSTALL_FILE}"
        SetErrorLevel 1
        Abort "所选目录已有同名卸载程序，请选择另一个安装目录。"
    ${EndIf}
    ClearErrors
    SetOutPath "$INSTDIR\thumbnail"
    SetOverwrite ifnewer
    File "/oname=${THUMB_DLL}" "${THUMB_BINARY}"
    SetOutPath "$INSTDIR"
    SetOverwrite on
    File "/oname=${APP_FILE}" "${APP_EXE}"
    ${If} ${Errors}
        SetErrorLevel 1
        Abort "程序文件写入失败。请关闭正在运行的模型快览后重试。"
    ${EndIf}
    WriteUninstaller "$INSTDIR\${UNINSTALL_FILE}"
    ${If} ${Errors}
        SetErrorLevel 1
        Abort "卸载程序写入失败。"
    ${EndIf}
    CreateShortcut "$SMPROGRAMS\${APP_NAME}.lnk" "$INSTDIR\${APP_FILE}"
    WriteRegStr HKCU "${APP_KEY}" "DisplayName" "${APP_NAME}"
    WriteRegStr HKCU "${APP_KEY}" "DisplayVersion" "${APP_VERSION}"
    WriteRegStr HKCU "${APP_KEY}" "DisplayIcon" "$INSTDIR\${APP_FILE}"
    WriteRegStr HKCU "${APP_KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${APP_KEY}" "UninstallString" '"$INSTDIR\${UNINSTALL_FILE}"'
    WriteRegStr HKCU "${APP_KEY}" "QuietUninstallString" '"$INSTDIR\${UNINSTALL_FILE}" /S'
    WriteRegDWORD HKCU "${APP_KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${APP_KEY}" "NoRepair" 1
    ClearErrors
    ExecWait '"$INSTDIR\${APP_FILE}" --install-shell' $0
    ${If} ${Errors}
    ${OrIf} $0 != 0
        SetErrorLevel 1
        Abort "文件关联与缩略图注册失败。请重新运行安装程序。"
    ${EndIf}
SectionEnd

Section /o "在桌面创建快捷方式"
    CreateShortcut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_FILE}"
SectionEnd

Section "Uninstall"
    SetShellVarContext current
    SetRegView 64
    SetOutPath "$TEMP"
    ReadRegStr $0 HKCU "${APP_KEY}" "InstallLocation"
    ${If} $0 == $INSTDIR
        ${If} ${FileExists} "$INSTDIR\${APP_FILE}"
            ClearErrors
            ExecWait '"$INSTDIR\${APP_FILE}" --uninstall-shell' $1
            ${If} ${Errors}
            ${OrIf} $1 != 0
                SetErrorLevel 1
                Abort "无法注销模型快览的文件关联与缩略图。请重试。"
            ${EndIf}
        ${Else}
            SetErrorLevel 1
            MessageBox MB_OK|MB_ICONSTOP "模型快览主程序缺失，无法清理文件关联。请先重新安装以修复，再卸载。" /SD IDOK
            Abort
        ${EndIf}
        Delete "$SMPROGRAMS\${APP_NAME}.lnk"
        Delete "$DESKTOP\${APP_NAME}.lnk"
        DeleteRegKey HKCU "${APP_KEY}"
    ${EndIf}
    Delete "$INSTDIR\${APP_FILE}"
    Delete /REBOOTOK "$INSTDIR\thumbnail\model-preview-thumbnail-*.dll"
    RMDir /REBOOTOK "$INSTDIR\thumbnail"
    Delete "$INSTDIR\${UNINSTALL_FILE}"
    RMDir "$INSTDIR"
SectionEnd
