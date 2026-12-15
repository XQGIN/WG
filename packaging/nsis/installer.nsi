; ─────────────────────────────────────────────────────────────────────────────
; Wallhaven Go 安装包（NSIS 3.x，Unicode，简体中文界面）
;
; 由 scripts/package.ps1 调用，必要参数通过 /D 传入：
;
;   makensis /DVERSION=0.1.0 /DSTAGE_DIR=<暂存目录> /DOUT_FILE=<输出 exe> ^
;            /DICON=<icon.ico> /DLICENSE_FILE=<LICENSE> installer.nsi
;
; - 主程序安装名为「Wallhaven Go」（Wallhaven Go.exe）
; - 安装位置可由用户在「选择安装位置」页自定义，默认装到当前用户目录
;   （%LOCALAPPDATA%\Programs\Wallhaven Go），无需管理员权限即可保存设置
; - 界面语言：简体中文（SimpChinese）
; ─────────────────────────────────────────────────────────────────────────────

Unicode true
!include "MUI2.nsh"
!include "FileFunc.nsh"

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef STAGE_DIR
  !error "缺少 /DSTAGE_DIR=<暂存目录>"
!endif
!ifndef OUT_FILE
  !define OUT_FILE "WallhavenGo_Setup.exe"
!endif
!ifndef ICON_FILE
  !define ICON_FILE "${STAGE_DIR}\icon.ico"
!endif
!ifndef LICENSE_FILE
  !define LICENSE_FILE "${STAGE_DIR}\LICENSE"
!endif

!define APPNAME "Wallhaven Go"
!define APPID "WallhavenGo"
!define PUBLISHER "Wallhaven Go"
!define EXE_NAME "Wallhaven Go.exe"
!define REG_UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APPID}"
!define REG_APPDATA "Software\${APPNAME}"

Name "${APPNAME} ${VERSION}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\${APPNAME}"
InstallDirRegKey HKCU "${REG_UNINSTALL}" "InstallLocation"
; 默认装到当前用户目录，普通用户无需管理员权限即可安装与保存设置。
; 需要装到 %ProgramFiles% 时，请右键安装包「以管理员身份运行」。
RequestExecutionLevel user
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUninstDetails show

; ── 版本信息 ────────────────────────────────────────────────────────────────
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APPNAME}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "${APPNAME} 安装程序"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "GPL-3.0-only"
VIAddVersionKey "CompanyName" "${PUBLISHER}"

; ── 界面 ────────────────────────────────────────────────────────────────────
!define MUI_ICON "${ICON_FILE}"
!define MUI_UNICON "${ICON_FILE}"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_TITLE "安装完成"
!define MUI_FINISHPAGE_TEXT "${APPNAME} ${VERSION} 已安装。$\r$\n$\r$\n点击「完成」关闭安装程序。"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE_NAME}"
!define MUI_FINISHPAGE_RUN_TEXT "立即启动 ${APPNAME}"
!define MUI_UNCONFIRMPAGE_TEXT_TOP "即将从 $INSTDIR 卸载 ${APPNAME}。$\r$\n$\r$\n卸载前请先关闭程序。"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "${LICENSE_FILE}"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "SimpChinese"

; ── 安装位置校验：选中的目录必须可写 ────────────────────────────────────────
; 程序会把配置（settings.v2.json）写进安装目录，所以目录必须可写；
; 例如选 %ProgramFiles% 时需要管理员权限。
Function .onVerifyInstDir
  ClearErrors
  CreateDirectory "$INSTDIR"
  FileOpen $0 "$INSTDIR\.wallhaven-go-write-test" w
  IfErrors not_writable
  FileClose $0
  Delete "$INSTDIR\.wallhaven-go-write-test"
  Return
  not_writable:
    MessageBox MB_OK|MB_ICONEXCLAMATION "无法写入 $INSTDIR。$\r$\n$\r$\n请选择其他位置；若要安装到 Program Files，请右键安装包并选择「以管理员身份运行」。"
    Abort
FunctionEnd

Function .onInit
  SetShellVarContext current
FunctionEnd

; ── 安装 ────────────────────────────────────────────────────────────────────
Section "主程序（必需）" SEC_MAIN
  SectionIn RO

  SetOutPath "$INSTDIR"
  File "${STAGE_DIR}\${EXE_NAME}"
  File "${STAGE_DIR}\LICENSE"
  File /nonfatal "${STAGE_DIR}\README.md"

  SetOutPath "$INSTDIR\locales"
  File "${STAGE_DIR}\locales\zh_CN.json"
  File "${STAGE_DIR}\locales\en_US.json"

  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\Uninstall.exe"

  WriteRegStr HKCU "${REG_UNINSTALL}" "DisplayName" "${APPNAME}"
  WriteRegStr HKCU "${REG_UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${REG_UNINSTALL}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKCU "${REG_UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${REG_UNINSTALL}" "DisplayIcon" "$INSTDIR\${EXE_NAME}"
  WriteRegStr HKCU "${REG_UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${REG_UNINSTALL}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${REG_UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${REG_UNINSTALL}" "NoRepair" 1

  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${REG_UNINSTALL}" "EstimatedSize" "$0"
SectionEnd

Section "开始菜单快捷方式" SEC_STARTMENU
  CreateDirectory "$SMPROGRAMS\${APPNAME}"
  CreateShortCut "$SMPROGRAMS\${APPNAME}\${APPNAME}.lnk" "$INSTDIR\${EXE_NAME}"
  CreateShortCut "$SMPROGRAMS\${APPNAME}\卸载 ${APPNAME}.lnk" "$INSTDIR\Uninstall.exe"
SectionEnd

Section /o "桌面快捷方式" SEC_DESKTOP
  CreateShortCut "$DESKTOP\${APPNAME}.lnk" "$INSTDIR\${EXE_NAME}"
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_MAIN} "${APPNAME} 主程序与界面语言资源。"
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_STARTMENU} "在开始菜单创建「${APPNAME}」与卸载快捷方式。"
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_DESKTOP} "在桌面创建「${APPNAME}」快捷方式。"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

; ── 卸载 ────────────────────────────────────────────────────────────────────
Function un.onInit
  SetShellVarContext current
FunctionEnd

; 注意：卸载段必须以 `un.` 开头，否则会被当成安装段执行（安装完就把文件删掉）。
Section "un.卸载"
  Delete "$INSTDIR\${EXE_NAME}"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\Uninstall.exe"
  Delete "$INSTDIR\locales\zh_CN.json"
  Delete "$INSTDIR\locales\en_US.json"
  RMDir "$INSTDIR\locales"

  Delete "$SMPROGRAMS\${APPNAME}\${APPNAME}.lnk"
  Delete "$SMPROGRAMS\${APPNAME}\卸载 ${APPNAME}.lnk"
  RMDir "$SMPROGRAMS\${APPNAME}"
  Delete "$DESKTOP\${APPNAME}.lnk"

  DeleteRegKey HKCU "${REG_UNINSTALL}"

  ; 配置与断点状态默认保留；用户确认后才一并删除。
  IfFileExists "$INSTDIR\settings.v2.json" 0 cleanup
    MessageBox MB_YESNO|MB_ICONQUESTION "是否同时删除配置（settings.v2.json）与迁移备份？$\r$\n$\r$\n选择「否」将保留这些文件，下次安装后继续沿用。" IDNO cleanup
    Delete "$INSTDIR\settings.v2.json"
    Delete "$INSTDIR\settings.json"
    RMDir /r "$INSTDIR\.migration_backup"

  cleanup:
    RMDir "$INSTDIR"
SectionEnd
