Unicode true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "WinVer.nsh"
!include "x64.nsh"

!define APP_NAME "Model Quicklook"
!define APP_FILE "model-preview.exe"
!define UNINSTALL_FILE "ModelQuicklook-Uninstall.exe"
!define APP_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\ModelQuicklook"
!define THUMB_DLL "model-preview-thumbnail-${APP_VERSION}.dll"

Name "${APP_NAME}"
OutFile "${SETUP_OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\ModelQuicklook"
VIProductVersion "${APP_VERSION}.0"
VIAddVersionKey /LANG=1033 "FileDescription" "${APP_NAME} Setup"
VIAddVersionKey /LANG=1033 "ProductName" "${APP_NAME}"
VIAddVersionKey /LANG=1033 "FileVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=1033 "LegalCopyright" ""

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
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "Japanese"
!insertmacro MUI_LANGUAGE "Korean"

LangString platform ${LANG_ENGLISH} "Model Quicklook requires Windows 10 or later with x64 support."
LangString platform ${LANG_SIMPCHINESE} "模型快览需要支持 x64 应用的 64 位 Windows 10 或更新版本。"
LangString platform ${LANG_JAPANESE} "Windows 10 以降の x64 対応環境が必要です。"
LangString platform ${LANG_KOREAN} "x64를 지원하는 Windows 10 이상이 필요합니다."
LangString app ${LANG_ENGLISH} "Model Quicklook (required)"
LangString app ${LANG_SIMPCHINESE} "模型快览（必需）"
LangString app ${LANG_JAPANESE} "Model Quicklook（必須）"
LangString app ${LANG_KOREAN} "Model Quicklook (필수)"
LangString taken ${LANG_ENGLISH} "An app with the same name exists. Choose a different folder."
LangString taken ${LANG_SIMPCHINESE} "所选目录已有同名程序，请选择另一个安装目录。"
LangString taken ${LANG_JAPANESE} "同名のアプリがあります。別のフォルダーを選択してください。"
LangString taken ${LANG_KOREAN} "같은 이름의 프로그램이 있습니다. 다른 폴더를 선택하세요."
LangString existing ${LANG_ENGLISH} "An uninstaller with the same name exists. Choose a different folder."
LangString existing ${LANG_SIMPCHINESE} "所选目录已有同名卸载程序，请选择另一个安装目录。"
LangString existing ${LANG_JAPANESE} "同名のアンインストーラーがあります。別のフォルダーを選択してください。"
LangString existing ${LANG_KOREAN} "같은 이름의 제거 프로그램이 있습니다. 다른 폴더를 선택하세요."
LangString writeFailed ${LANG_ENGLISH} "Close Model Quicklook and try again."
LangString writeFailed ${LANG_SIMPCHINESE} "程序文件写入失败。请关闭正在运行的模型快览后重试。"
LangString writeFailed ${LANG_JAPANESE} "アプリを閉じて、もう一度お試しください。"
LangString writeFailed ${LANG_KOREAN} "프로그램을 닫고 다시 시도하세요."
LangString uninstallerFailed ${LANG_ENGLISH} "Could not write the uninstaller."
LangString uninstallerFailed ${LANG_SIMPCHINESE} "卸载程序写入失败。"
LangString uninstallerFailed ${LANG_JAPANESE} "アンインストーラーを書き込めません。"
LangString uninstallerFailed ${LANG_KOREAN} "제거 프로그램을 저장하지 못했습니다."
LangString registerFailed ${LANG_ENGLISH} "Could not register file associations or thumbnails. Run setup again."
LangString registerFailed ${LANG_SIMPCHINESE} "文件关联与缩略图注册失败。请重新运行安装程序。"
LangString registerFailed ${LANG_JAPANESE} "関連付けやサムネイルの登録に失敗しました。セットアップを再実行してください。"
LangString registerFailed ${LANG_KOREAN} "파일 연결 및 미리 보기 등록에 실패했습니다. 다시 설치하세요."
LangString desktop ${LANG_ENGLISH} "Create a desktop shortcut"
LangString desktop ${LANG_SIMPCHINESE} "在桌面创建快捷方式"
LangString desktop ${LANG_JAPANESE} "デスクトップにショートカットを作成"
LangString desktop ${LANG_KOREAN} "바탕 화면에 바로 가기 만들기"
LangString un.removeFailed ${LANG_ENGLISH} "Could not remove file associations and thumbnails. Try again."
LangString un.removeFailed ${LANG_SIMPCHINESE} "无法注销模型快览的文件关联与缩略图。请重试。"
LangString un.removeFailed ${LANG_JAPANESE} "関連付けとサムネイルを解除できません。再試行してください。"
LangString un.removeFailed ${LANG_KOREAN} "파일 연결과 미리 보기를 제거하지 못했습니다. 다시 시도하세요."
LangString un.missing ${LANG_ENGLISH} "The app is missing. Reinstall it before uninstalling."
LangString un.missing ${LANG_SIMPCHINESE} "模型快览主程序缺失，无法清理文件关联。请先重新安装以修复，再卸载。"
LangString un.missing ${LANG_JAPANESE} "アプリが見つかりません。再インストール後に削除してください。"
LangString un.missing ${LANG_KOREAN} "앱을 찾을 수 없습니다. 다시 설치한 후 제거하세요."

Var ExistingInstall
Var LinkName

Function .onInit
    StrCpy $LANGUAGE ${LANG_ENGLISH}
    ${IfNot} ${Silent}
        !insertmacro MUI_LANGDLL_DISPLAY
    ${EndIf}
    ${IfNot} ${AtLeastWin10}
    ${OrIfNot} ${RunningX64}
        MessageBox MB_OK|MB_ICONSTOP "$(platform)"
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

Section "$(app)"
    SectionIn RO
    ${If} $ExistingInstall == ""
    ${AndIf} ${FileExists} "$INSTDIR\${APP_FILE}"
        SetErrorLevel 1
        Abort "$(taken)"
    ${EndIf}
    ${If} $ExistingInstall == ""
    ${AndIf} ${FileExists} "$INSTDIR\${UNINSTALL_FILE}"
        SetErrorLevel 1
        Abort "$(existing)"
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
        Abort "$(writeFailed)"
    ${EndIf}
    WriteUninstaller "$INSTDIR\${UNINSTALL_FILE}"
    ${If} ${Errors}
        SetErrorLevel 1
        Abort "$(uninstallerFailed)"
    ${EndIf}
    StrCpy $LinkName "${APP_NAME}"
    ${If} $ExistingInstall != ""
    ${AndIf} ${FileExists} "$SMPROGRAMS\模型快览.lnk"
        StrCpy $LinkName "模型快览"
    ${EndIf}
    WriteRegStr HKCU "${APP_KEY}" "ShortcutName" "$LinkName"
    WriteRegStr HKCU "${APP_KEY}" "InstallerLanguage" "$LANGUAGE"
    CreateShortcut "$SMPROGRAMS\$LinkName.lnk" "$INSTDIR\${APP_FILE}"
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
        Abort "$(registerFailed)"
    ${EndIf}
SectionEnd

Section /o "$(desktop)"
    CreateShortcut "$DESKTOP\$LinkName.lnk" "$INSTDIR\${APP_FILE}"
SectionEnd

Function un.onInit
    SetRegView 64
    ReadRegStr $0 HKCU "${APP_KEY}" "InstallerLanguage"
    ${If} $0 != ""
        StrCpy $LANGUAGE $0
    ${EndIf}
    ReadRegStr $LinkName HKCU "${APP_KEY}" "ShortcutName"
    ${If} $LinkName != "模型快览"
        StrCpy $LinkName "${APP_NAME}"
    ${EndIf}
FunctionEnd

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
                Abort "$(un.removeFailed)"
            ${EndIf}
        ${Else}
            SetErrorLevel 1
            MessageBox MB_OK|MB_ICONSTOP "$(un.missing)" /SD IDOK
            Abort
        ${EndIf}
        Delete "$SMPROGRAMS\$LinkName.lnk"
        Delete "$DESKTOP\$LinkName.lnk"
        DeleteRegKey HKCU "${APP_KEY}"
    ${EndIf}
    Delete "$INSTDIR\${APP_FILE}"
    Delete /REBOOTOK "$INSTDIR\thumbnail\model-preview-thumbnail-*.dll"
    RMDir /REBOOTOK "$INSTDIR\thumbnail"
    Delete "$INSTDIR\${UNINSTALL_FILE}"
    RMDir "$INSTDIR"
SectionEnd
