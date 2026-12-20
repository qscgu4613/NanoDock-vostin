; NanoDock Windows x64 Installer Script (Inno Setup 6 / 7)
; Built via packaging/windows/build-release.ps1

#ifndef MyAppVersion
  #define MyAppVersion "0.2.4"
#endif

#ifndef MyAppVersionLabel
  #define MyAppVersionLabel "v0.2.4"
#endif

#ifndef MyStageDir
  #define MyStageDir "..\..\dist\_stage_nanodock"
#endif

#ifndef MyOutputDir
  #define MyOutputDir "..\..\dist"
#endif

#ifndef MyOutputBaseFilename
  #define MyOutputBaseFilename "NanoDock-" + MyAppVersionLabel + "-x64-Setup"
#endif

#define MyAppName "NanoDock"
#define MyAppPublisher "NanoDock"
#define MyAppURL "https://github.com/DimoADE/NanoDock"
#define MyAppExeName "NanoDock.exe"

[Setup]
AppId={{7E8B2F1C-5A4D-4B9E-8C21-9A3F0D6E4B12}}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersionLabel}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}/issues
AppUpdatesURL={#MyAppURL}/releases
VersionInfoVersion={#MyAppVersion}.0
VersionInfoCompany={#MyAppPublisher}
VersionInfoDescription={#MyAppName} Installer
VersionInfoProductName={#MyAppName}
VersionInfoProductVersion={#MyAppVersion}

DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19041

LicenseFile={#MyStageDir}\LICENSE
SetupIconFile=assets\nanodock.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
UninstallDisplayName={#MyAppName}

OutputDir={#MyOutputDir}
OutputBaseFilename={#MyOutputBaseFilename}
Compression=lzma2/ultra64
SolidCompression=yes
LZMAUseSeparateProcess=yes
WizardStyle=modern
ShowLanguageDialog=auto
LanguageDetectionMethod=uilanguage

CloseApplications=yes
CloseApplicationsFilter=*.exe,*.dll
RestartApplications=no

[Languages]
Name: "chinesesimplified"; MessagesFile: "languages\ChineseSimplified.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
chinesesimplified.TaskDesktopIcon=创建桌面快捷方式
english.TaskDesktopIcon=Create a desktop shortcut
chinesesimplified.TaskAutostart=登录 Windows 时自动启动 NanoDock
english.TaskAutostart=Start NanoDock automatically when signing in to Windows
chinesesimplified.TaskArchiveAssoc=将 NanoArchive 注册为压缩文件处理程序（可选）
english.TaskArchiveAssoc=Register NanoArchive as archive file handler (optional)
chinesesimplified.TaskNanoSearchSvc=安装 NanoSearch 极速 NTFS 文件索引服务（可选，仅管理员模式）
english.TaskNanoSearchSvc=Install NanoSearch live NTFS file indexing service (optional, admin mode)
chinesesimplified.LaunchApp=立即启动 NanoDock
english.LaunchApp=Launch NanoDock now
chinesesimplified.SafeModeShortcut=NanoDock (保留原任务栏安全模式)
english.SafeModeShortcut=NanoDock (Keep Windows Taskbar)
chinesesimplified.RestoreTaskbarShortcut=恢复 Windows 原生任务栏
english.RestoreTaskbarShortcut=Restore Windows Taskbar
chinesesimplified.UninstallShortcut=卸载 NanoDock
english.UninstallShortcut=Uninstall NanoDock
chinesesimplified.RemoveUserDataPrompt=是否同时删除 NanoDock 的个人配置与缓存数据？%n%n选择「否」将保留您的 Dock 布局、小组件和偏好设置，方便今后重新安装。
english.RemoveUserDataPrompt=Do you also want to remove NanoDock user settings and cached data?%n%nChoose No to keep your Dock pins, widgets, and preferences for future reinstalls.

[Tasks]
Name: "desktopicon"; Description: "{cm:TaskDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "autostart"; Description: "{cm:TaskAutostart}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "archiveassoc"; Description: "{cm:TaskArchiveAssoc}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "nanosearchsvc"; Description: "{cm:TaskNanoSearchSvc}"; GroupDescription: "{cm:AdditionalIcons}"; Check: IsAdminInstallMode; Flags: unchecked

[Files]
; NanoAppManager is built into NanoDock.exe (on-demand UAC via `--appmgr-elevated`; no extra helper binary).
Source: "{#MyStageDir}\NanoDock.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#MyStageDir}\nanosearch-svc.exe"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist; Check: ShouldInstallNanoSearchSvc
Source: "{#MyStageDir}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#MyStageDir}\README.zh-CN.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#MyStageDir}\CHANGELOG.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#MyStageDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "assets\archive-*.ico"; DestDir: "{app}\icons"; Flags: ignoreversion

[InstallDelete]
; Remove legacy sibling tray_tap.dll from older installs so NanoDock.exe always loads its up-to-date embedded DLL.
Type: files; Name: "{app}\tray_tap.dll"
; Remove legacy onboarding preview assets left over from older installs.
Type: filesandordirs; Name: "{app}\assets\onboarding"

[Icons]
Name: "{autoprograms}\{#MyAppName}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppExeName}"
Name: "{autoprograms}\{#MyAppName}\{cm:SafeModeShortcut}"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--keep-taskbar"; IconFilename: "{app}\{#MyAppExeName}"
Name: "{autoprograms}\{#MyAppName}\{cm:RestoreTaskbarShortcut}"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--restore-desktop"; IconFilename: "{app}\{#MyAppExeName}"
Name: "{autoprograms}\{#MyAppName}\{cm:UninstallShortcut}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Registry]
; Matches shell-win32/src/autostart/registration.rs exactly:
;   HKCU\Software\Microsoft\Windows\CurrentVersion\Run\NanoDock = "<abs-exe-path>"
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "NanoDock"; ValueData: """{app}\{#MyAppExeName}"""; Tasks: autostart; Flags: uninsdeletevalue
; Also clean up any Run entry registered inside NanoDock Settings upon uninstall.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueName: "NanoDock"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "{app}\{#MyAppExeName}"; Parameters: "--archive-register-assoc"; Tasks: archiveassoc; Flags: runhidden
Filename: "{sys}\sc.exe"; Parameters: "create NanoSearchService binPath= ""\""{app}\nanosearch-svc.exe\"""" start= auto DisplayName= ""NanoDock NanoSearch NTFS Index Service"""; Tasks: nanosearchsvc; Check: IsAdminInstallMode; Flags: runhidden
Filename: "{sys}\sc.exe"; Parameters: "start NanoSearchService"; Tasks: nanosearchsvc; Check: IsAdminInstallMode; Flags: runhidden
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchApp}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\{#MyAppExeName}"; Flags: nowait postinstall; Check: ShouldRelaunchAfterAutoUpdate

[UninstallRun]
Filename: "{app}\{#MyAppExeName}"; Parameters: "--restore-archive-assoc"; Flags: runhidden skipifdoesntexist; RunOnceId: "RestoreArchiveAssocBeforeUninstall"
Filename: "{sys}\sc.exe"; Parameters: "stop NanoSearchService"; Flags: runhidden; RunOnceId: "StopNanoSearchService"
Filename: "{sys}\sc.exe"; Parameters: "delete NanoSearchService"; Flags: runhidden; RunOnceId: "DeleteNanoSearchService"
Filename: "{app}\{#MyAppExeName}"; Parameters: "--nanomonitor-revoke-on-uninstall"; Flags: runhidden skipifdoesntexist; RunOnceId: "RevokeMonitorInspection"
Filename: "{app}\{#MyAppExeName}"; Parameters: "--restore-desktop"; Flags: runhidden skipifdoesntexist; RunOnceId: "RestoreDesktopBeforeUninstall"

[Code]
const
  EVENT_MODIFY_STATE = $0002;
  REPLACE_EVENT_NAME = 'Local\RuneMacShellReplaceEvent';
  FILE_ACCESS_WRITE_DELETE = $40010000; { GENERIC_WRITE | DELETE }
  FILE_OPEN_EXISTING = 3;
  FILE_ATTR_NORMAL = $00000080;
  INVALID_WIN_HANDLE = $FFFFFFFF;

var
  SkipNanoSearchSvcInstall: Boolean;
  RestartNanoSearchSvcAfterInstall: Boolean;

function OpenEventW(dwDesiredAccess: DWORD; bInheritHandle: BOOL; lpName: string): THandle;
  external 'OpenEventW@kernel32.dll stdcall';

function SetEvent(hEvent: THandle): BOOL;
  external 'SetEvent@kernel32.dll stdcall';

function CloseHandle(hObject: THandle): BOOL;
  external 'CloseHandle@kernel32.dll stdcall';

function CreateFileW(
  lpFileName: string;
  dwDesiredAccess: DWORD;
  dwShareMode: DWORD;
  lpSecurityAttributes: Longint;
  dwCreationDisposition: DWORD;
  dwFlagsAndAttributes: DWORD;
  hTemplateFile: THandle): THandle;
  external 'CreateFileW@kernel32.dll stdcall';

function IsFileLockedForReplace(const FilePath: string): Boolean;
var
  H: THandle;
begin
  Result := False;
  if not FileExists(FilePath) then
    Exit;
  H := CreateFileW(FilePath, FILE_ACCESS_WRITE_DELETE, 0, 0, FILE_OPEN_EXISTING, FILE_ATTR_NORMAL, 0);
  if (H = INVALID_WIN_HANDLE) or (H = 0) then
    Result := True
  else
    CloseHandle(H);
end;

function EscapePsSingleQuoted(const S: string): string;
begin
  Result := S;
  StringChangeEx(Result, '''', '''''', True);
end;

function ShouldInstallNanoSearchSvc(): Boolean;
begin
  Result := not SkipNanoSearchSvcInstall;
end;

function ShouldRelaunchAfterAutoUpdate(): Boolean;
begin
  Result := WizardSilent and (CompareText(ExpandConstant('{param:AUTOUPDATE|0}'), '1') = 0);
end;

procedure PrepareNanoSearchServiceForUpgrade();
var
  InstalledSvc: string;
  StagedSvc: string;
  WaitMs: Integer;
  ResultCode: Integer;
  PsCmd: string;
  PsParams: string;
begin
  SkipNanoSearchSvcInstall := False;
  RestartNanoSearchSvcAfterInstall := False;

  InstalledSvc := ExpandConstant('{app}\nanosearch-svc.exe');
  if not IsFileLockedForReplace(InstalledSvc) then
    Exit;

  { Extract the new nanosearch-svc.exe to compare SHA-256 before touching the running service. }
  try
    ExtractTemporaryFile('nanosearch-svc.exe');
    StagedSvc := ExpandConstant('{tmp}\nanosearch-svc.exe');
  except
    StagedSvc := '';
  end;

  { If the running service binary is already byte-identical, skip overwriting it cleanly
    (avoids Error 5 access denied and avoids unnecessarily dropping the live NTFS index). }
  if (StagedSvc <> '') and FileExists(StagedSvc) then
  begin
    if CompareText(GetSHA256OfFile(StagedSvc), GetSHA256OfFile(InstalledSvc)) = 0 then
    begin
      SkipNanoSearchSvcInstall := True;
      Exit;
    end;
  end;

  { Running service binary differs from the new build. }
  if IsAdmin then
  begin
    Exec(ExpandConstant('{sys}\sc.exe'), 'stop NanoSearchService', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    WaitMs := 0;
    while (WaitMs < 6000) and IsFileLockedForReplace(InstalledSvc) do
    begin
      Sleep(150);
      WaitMs := WaitMs + 150;
    end;
    if not IsFileLockedForReplace(InstalledSvc) then
      RestartNanoSearchSvcAfterInstall := True
    else
      SkipNanoSearchSvcInstall := True;
  end
  else if (StagedSvc <> '') and FileExists(StagedSvc) then
  begin
    { Per-user installer: perform stop + copy + restart in a single elevated helper so the user
      sees at most one UAC prompt and never hits DeleteFile Error 5. }
    PsCmd :=
      '$src=''' + EscapePsSingleQuoted(StagedSvc) + ''';' +
      '$dst=''' + EscapePsSingleQuoted(InstalledSvc) + ''';' +
      '& sc.exe stop NanoSearchService | Out-Null;' +
      'for($i=0;$i -lt 40;$i++){' +
      '$q=(& sc.exe query NanoSearchService 2>$null | Out-String);' +
      'if($q -match ''STOPPED'' -or $LASTEXITCODE -ne 0){break};' +
      'Start-Sleep -Milliseconds 150};' +
      'Copy-Item -LiteralPath $src -Destination $dst -Force;' +
      '& sc.exe start NanoSearchService | Out-Null';
    PsParams := '-NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -Command "' + PsCmd + '"';
    ShellExec(
      'runas',
      ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
      PsParams,
      '',
      SW_HIDE,
      ewWaitUntilTerminated,
      ResultCode
    );
    { Whether the elevated helper replaced & restarted the service or the user cancelled UAC,
      avoid letting Inno Setup fail with DeleteFile Error 5 on a still-locked service binary. }
    if IsFileLockedForReplace(InstalledSvc) or
       (CompareText(GetSHA256OfFile(StagedSvc), GetSHA256OfFile(InstalledSvc)) = 0) then
      SkipNanoSearchSvcInstall := True;
  end
  else
    SkipNanoSearchSvcInstall := True;
end;

{ Signals any live NanoDock / shell-app instance to restore native Windows taskbar cleanly and exit. }
procedure GracefullyStopRunningNanoDock();
var
  EvtHandle: THandle;
  WaitMs: Integer;
begin
  EvtHandle := OpenEventW(EVENT_MODIFY_STATE, False, REPLACE_EVENT_NAME);
  if EvtHandle = 0 then
    Exit;

  SetEvent(EvtHandle);
  CloseHandle(EvtHandle);

  WaitMs := 0;
  while WaitMs < 8000 do
  begin
    Sleep(100);
    WaitMs := WaitMs + 100;
    EvtHandle := OpenEventW(EVENT_MODIFY_STATE, False, REPLACE_EVENT_NAME);
    if EvtHandle = 0 then
    begin
      Sleep(250);
      Exit;
    end;
    CloseHandle(EvtHandle);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): string;
begin
  GracefullyStopRunningNanoDock();
  PrepareNanoSearchServiceForUpgrade();
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  ResultCode: Integer;
begin
  if (CurStep = ssPostInstall) and RestartNanoSearchSvcAfterInstall then
  begin
    Exec(ExpandConstant('{sys}\sc.exe'), 'start NanoSearchService', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
    RestartNanoSearchSvcAfterInstall := False;
  end;
end;

function InitializeUninstall(): Boolean;
begin
  GracefullyStopRunningNanoDock();
  Result := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  RoamingDir: string;
  LocalDir: string;
begin
  if CurUninstallStep = usPostUninstall then
  begin
    RoamingDir := ExpandConstant('{userappdata}\rune-mac-shell');
    LocalDir := ExpandConstant('{localappdata}\rune-mac-shell');
    if (DirExists(RoamingDir) or DirExists(LocalDir)) and (not UninstallSilent) then
    begin
      if MsgBox(CustomMessage('RemoveUserDataPrompt'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      begin
        if DirExists(RoamingDir) then
          DelTree(RoamingDir, True, True, True);
        if DirExists(LocalDir) then
          DelTree(LocalDir, True, True, True);
      end;
    end;
  end;
end;
