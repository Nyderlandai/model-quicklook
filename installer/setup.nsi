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
!define THUMB_CLSID "{EB7151C4-239F-4590-9FA4-6878E2EF1AE3}"
!define THUMB_IID "{E357FCCD-A995-4576-B01F-234630154E96}"
!define THUMB_SERVER "Software\Classes\CLSID\${THUMB_CLSID}\InprocServer32"

!macro RegisterThumbnail Ext
    ClearErrors
    ReadRegStr $0 HKCR "${Ext}\ShellEx\${THUMB_IID}" ""
    ReadRegStr $1 HKCR "SystemFileAssociations\${Ext}\ShellEx\${THUMB_IID}" ""
    ReadRegStr $2 HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\${Ext}\UserChoice" "ProgId"
    ${If} $2 == ""
        ReadRegStr $2 HKCR "${Ext}" ""
    ${EndIf}
    StrCpy $3 ""
    ${If} $2 != ""
        ReadRegStr $3 HKCR "$2\ShellEx\${THUMB_IID}" ""
    ${EndIf}
    ${If} $0 == ""
    ${AndIf} $1 == ""
    ${AndIf} $3 == ""
        ClearErrors
        WriteRegStr HKCU "Software\Classes\SystemFileAssociations\${Ext}\ShellEx\${THUMB_IID}" "" "${THUMB_CLSID}"
        ${If} ${Errors}
            SetErrorLevel 1
            Abort "资源管理器缩略图注册失败。"
        ${EndIf}
    ${EndIf}
!macroend

!macro UnregisterThumbnail Ext
    ReadRegStr $0 HKCU "Software\Classes\SystemFileAssociations\${Ext}\ShellEx\${THUMB_IID}" ""
    ${If} $0 == "${THUMB_CLSID}"
        DeleteRegValue HKCU "Software\Classes\SystemFileAssociations\${Ext}\ShellEx\${THUMB_IID}" ""
        DeleteRegKey /ifempty HKCU "Software\Classes\SystemFileAssociations\${Ext}\ShellEx\${THUMB_IID}"
        DeleteRegKey /ifempty HKCU "Software\Classes\SystemFileAssociations\${Ext}\ShellEx"
        DeleteRegKey /ifempty HKCU "Software\Classes\SystemFileAssociations\${Ext}"
    ${EndIf}
!macroend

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
    WriteRegStr HKCU "${THUMB_SERVER}" "" "$INSTDIR\thumbnail\${THUMB_DLL}"
    WriteRegStr HKCU "${THUMB_SERVER}" "ThreadingModel" "Apartment"
    ${If} ${Errors}
        SetErrorLevel 1
        Abort "资源管理器缩略图注册失败。"
    ${EndIf}
    !insertmacro RegisterThumbnail ".glb"
    !insertmacro RegisterThumbnail ".fbx"
    !insertmacro RegisterThumbnail ".obj"
    System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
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
        Delete "$SMPROGRAMS\${APP_NAME}.lnk"
        Delete "$DESKTOP\${APP_NAME}.lnk"
        DeleteRegKey HKCU "${APP_KEY}"
    ${EndIf}
    ReadRegStr $0 HKCU "${THUMB_SERVER}" ""
    ${If} $0 == "$INSTDIR\thumbnail\${THUMB_DLL}"
        !insertmacro UnregisterThumbnail ".glb"
        !insertmacro UnregisterThumbnail ".fbx"
        !insertmacro UnregisterThumbnail ".obj"
        DeleteRegValue HKCU "${THUMB_SERVER}" ""
        DeleteRegValue HKCU "${THUMB_SERVER}" "ThreadingModel"
        DeleteRegKey /ifempty HKCU "${THUMB_SERVER}"
        DeleteRegKey /ifempty HKCU "Software\Classes\CLSID\${THUMB_CLSID}"
        System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
    ${EndIf}
    Delete "$INSTDIR\${APP_FILE}"
    Delete /REBOOTOK "$INSTDIR\thumbnail\model-preview-thumbnail-*.dll"
    RMDir /REBOOTOK "$INSTDIR\thumbnail"
    Delete "$INSTDIR\${UNINSTALL_FILE}"
    RMDir "$INSTDIR"
SectionEnd
