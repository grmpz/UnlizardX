; Build with installer\build.ps1, which supplies AppVersion and the ViGEmBus setup.
#ifndef AppVersion
  #error Run installer\build.ps1 instead of compiling this directly
#endif

#define AppName "UnlizardX"
#define AppExe "unlizardx.exe"
#define ViGEmSetup "ViGEmBus_1.22.0_x64_x86_arm64.exe"

[Setup]
; Never change AppId: it is how upgrades and the uninstaller find the app.
AppId={{B7C0E1D4-5A0F-4E0B-9C53-6E1F0A7D2C88}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
DefaultDirName={autopf}\{#AppName}
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
; StopApp below closes a running copy
CloseApplications=no
UninstallDisplayIcon={app}\{#AppExe}
OutputDir=..\dist
OutputBaseFilename={#AppName}-Setup-{#AppVersion}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Tasks]
Name: autostart; Description: "Start {#AppName} when Windows starts (recommended)"

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "ViGEmBus-LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "redist\{#ViGEmSetup}"; Flags: dontcopy

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"

[Registry]
Root: HKLM; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "{#AppName}"; ValueData: """{app}\{#AppExe}"""; Flags: uninsdeletevalue; Tasks: autostart
; Reinstalling with the box unticked turns autostart off again
Root: HKLM; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "{#AppName}"; Flags: deletevalue; Tasks: not autostart

[Run]
Filename: "{app}\{#AppExe}"; Description: "Start {#AppName} now"; Flags: nowait postinstall skipifsilent runasoriginaluser

[Code]
var
  DriverNeedsRestart: Boolean;

procedure StopApp;
var
  Code: Integer;
begin
  // Safe to force: Windows unplugs the virtual pad when the process ends.
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#AppExe}', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

function DriverInstalled: Boolean;
begin
  Result := RegKeyExists(HKLM, 'SYSTEM\CurrentControlSet\Services\ViGEmBus');
end;

// A non-empty result stops the installation and is shown to the user.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Result := '';
  StopApp;
  if DriverInstalled then
    Exit;

  ExtractTemporaryFile('{#ViGEmSetup}');
  if not Exec(ExpandConstant('{tmp}\{#ViGEmSetup}'), '/exenoui /qn /norestart', '', SW_HIDE, ewWaitUntilTerminated, Code) then
    Result := 'Could not start the ViGEmBus driver installer: ' + SysErrorMessage(Code)
  else if (Code = 3010) or (Code = 1641) then
    DriverNeedsRestart := True
  else if Code <> 0 then
    Result := 'The ViGEmBus driver installer failed with code ' + IntToStr(Code) + '.';
end;

function NeedRestart: Boolean;
begin
  Result := DriverNeedsRestart;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    StopApp
  else if (CurUninstallStep = usPostUninstall) and DriverInstalled then
    SuppressibleMsgBox('{#AppName} has been removed.' + #13#10#13#10 +
      'The ViGEmBus driver was left in place because other controller apps may use it. ' +
      'You can remove it separately in Windows Settings > Apps.',
      mbInformation, MB_OK, IDOK);
end;
