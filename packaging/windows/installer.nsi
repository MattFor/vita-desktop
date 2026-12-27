; The Windows installer: for the current user, without administrator rights, into %LOCALAPPDATA%\Programs\Vita Desktop.
; It also updates an older version. packaging/windows/package builds it:
;   makensis -DVERSION=x.y.z -DNUMBER=x.y.z.0 -DEXE=<vita-desktop.exe> -DTHIRD_PARTY=<text> -DOUTFILE=<setup.exe> installer.nsi

Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"

!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Vita Desktop"

Name "Vita Desktop"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\Vita Desktop"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ManifestDPIAware true
AutoCloseWindow true
ShowInstDetails nevershow
ShowUninstDetails nevershow
BrandingText "Vita Desktop ${VERSION}"

VIProductVersion "${NUMBER}"
VIAddVersionKey "ProductName" "Vita Desktop"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "Vita Desktop installer"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 MattFor"

; The version that is there, or nothing.
Var Old
Var FolderText

!define MUI_ICON "..\icon\vita-desktop.ico"
!define MUI_UNICON "..\icon\vita-desktop.ico"
!define MUI_PAGE_HEADER_TEXT "Vita Desktop ${VERSION}"
!define MUI_PAGE_HEADER_SUBTEXT "File explorer, screen and controls for a modded PlayStation Vita"
!define MUI_DIRECTORYPAGE_TEXT_TOP "$FolderText"
!define MUI_PAGE_CUSTOMFUNCTION_PRE FolderPre
!define MUI_PAGE_CUSTOMFUNCTION_SHOW FolderShow
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_HEADER_TEXT "Uninstall Vita Desktop"
!define MUI_PAGE_HEADER_SUBTEXT "The app, its Start menu entry and its settings are deleted."
!define MUI_UNCONFIRMPAGE_TEXT_TOP "Photos, recordings and copied files stay."
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
    ${IfNot} ${RunningX64}
        MessageBox MB_OK|MB_ICONSTOP "Vita Desktop needs a 64-bit version of Windows." /SD IDOK
        Abort
    ${EndIf}
FunctionEnd

Function FolderPre
    ReadRegStr $Old HKCU "${KEY}" "DisplayVersion"
    ${If} $Old == ""
        StrCpy $FolderText "The installation is for the current user only and needs no administrator rights. Vita Desktop opens when it is done."
    ${Else}
        StrCpy $FolderText "This replaces Vita Desktop $Old. The settings stay. Vita Desktop opens when it is done."
    ${EndIf}
FunctionEnd

; An update stays in its folder, so that no second copy is left.
Function FolderShow
    ${If} $Old != ""
        EnableWindow $mui.DirectoryPage.Directory 0
        EnableWindow $mui.DirectoryPage.BrowseButton 0
    ${EndIf}
FunctionEnd

; The app can be in the middle of a copy to the console, so it is not ended from here. Windows opens no program for
; writing while it runs. A silent run ends with exit code 5.
!macro WAIT_UNTIL_CLOSED prefix
    Function ${prefix}WaitUntilClosed
        ${DoWhile} ${FileExists} "$INSTDIR\vita-desktop.exe"
            ClearErrors
            FileOpen $0 "$INSTDIR\vita-desktop.exe" a
            ${IfNot} ${Errors}
                FileClose $0
                Return
            ${EndIf}
            ${If} ${Cmd} `MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Vita Desktop is open. Close it, then click Retry." /SD IDCANCEL IDCANCEL`
                SetErrorLevel 5
                Quit
            ${EndIf}
        ${Loop}
    FunctionEnd
!macroend
!insertmacro WAIT_UNTIL_CLOSED ""
!insertmacro WAIT_UNTIL_CLOSED "un."

Section
    Call WaitUntilClosed
    SetOutPath "$INSTDIR"
    File "/oname=vita-desktop.exe" "${EXE}"
    File "/oname=LICENSE.txt" "..\..\LICENSE"
    File "/oname=LICENSE-VITA-PC.txt" "..\..\LICENSE-VITA-PC"
    File "/oname=THIRD-PARTY.txt" "${THIRD_PARTY}"
    WriteUninstaller "$INSTDIR\Uninstall.exe"
    CreateShortcut "$SMPROGRAMS\Vita Desktop.lnk" "$INSTDIR\vita-desktop.exe"

    WriteRegStr HKCU "${KEY}" "DisplayName" "Vita Desktop"
    WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
    WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\vita-desktop.exe"
    WriteRegStr HKCU "${KEY}" "Publisher" "MattFor"
    WriteRegStr HKCU "${KEY}" "URLInfoAbout" "https://vita.mattfor.com"
    WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
    WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
    WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
    WriteRegDWORD HKCU "${KEY}" "NoModify" 1
    WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
    ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
    WriteRegDWORD HKCU "${KEY}" "EstimatedSize" $0
SectionEnd

Function .onInstSuccess
    ${IfNot} ${Silent}
        Exec '"$INSTDIR\vita-desktop.exe"'
    ${EndIf}
FunctionEnd

Section "Uninstall"
    Call un.WaitUntilClosed
    ; By name and not the whole folder: it can be one that has other files too.
    Delete "$INSTDIR\vita-desktop.exe"
    Delete "$INSTDIR\LICENSE.txt"
    Delete "$INSTDIR\LICENSE-VITA-PC.txt"
    Delete "$INSTDIR\THIRD-PARTY.txt"
    Delete "$INSTDIR\Uninstall.exe"
    RMDir "$INSTDIR"
    Delete "$SMPROGRAMS\Vita Desktop.lnk"
    DeleteRegKey HKCU "${KEY}"
    ; The app's settings, and its copies of files that other programs opened.
    RMDir /r "$APPDATA\vita-desktop"
    RMDir /r "$LOCALAPPDATA\vita-desktop"
SectionEnd
