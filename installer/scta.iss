#ifndef AppVersion
  #error Supply the scta-desktop Cargo version with /DAppVersion.
#endif

[Setup]
AppId={{E4BBCE55-7DA8-4E3F-9B52-DD231193AD89}
AppName=Star Citizen Telemetry Agent
AppVersion={#AppVersion}
AppPublisher=Jordan Sharplin
AppPublisherURL=https://scta.jsharplin.online/
AppSupportURL=https://github.com/Jordessey/SCTA/issues
AppUpdatesURL=https://github.com/Jordessey/SCTA/releases
DefaultDirName={localappdata}\Programs\SCTA
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
AppMutex=Local\SCTA.Running
SetupMutex=Local\SCTA.Setup
RestartApplications=no
UninstallDisplayIcon={app}\scta-desktop.exe
SetupIconFile=..\crates\scta-desktop\assets\scta.ico
InfoBeforeFile=before-install.txt
WizardStyle=modern
VersionInfoDescription=Star Citizen Telemetry Agent Setup
VersionInfoProductName=Star Citizen Telemetry Agent
VersionInfoTextVersion={#AppVersion}
Compression=lzma2
SolidCompression=yes
OutputDir=..\dist
OutputBaseFilename=SCTA-Setup-windows-x64

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "..\package\scta-desktop.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\package\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\package\CHANGELOG.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\package\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\package\THIRD_PARTY_NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\package\docs\*"; DestDir: "{app}\docs"; Flags: ignoreversion recursesubdirs
Source: "..\package\proto\LICENSE"; DestDir: "{app}\proto"; Flags: ignoreversion
Source: "..\package\proto\NOTICE"; DestDir: "{app}\proto"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\SCTA"; Filename: "{app}\scta-desktop.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\SCTA"; Filename: "{app}\scta-desktop.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\scta-desktop.exe"; Description: "Launch SCTA"; Flags: nowait postinstall skipifsilent

[Code]
function RemoveUserDataRequested: Boolean;
var
  Index: Integer;
begin
  Result := False;
  for Index := 1 to ParamCount do
    if CompareText(ParamStr(Index), '/PURGESCTADATA') = 0 then
    begin
      Result := True;
      Exit;
    end;

  if not UninstallSilent then
    Result := SuppressibleMsgBox(
      'Also remove your saved serial device settings and telemetry passphrase?' + #13#10 +
      'This also removes the data used by portable copies of SCTA for this Windows account.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  ResultCode: Integer;
begin
  if CurUninstallStep <> usUninstall then
    Exit;
  if not RemoveUserDataRequested then
    Exit;

  { Run before removing the executable so it can resolve its own configuration and credential. }
  if not Exec(ExpandConstant('{app}\scta-desktop.exe'), '--remove-user-data',
      '', SW_HIDE, ewWaitUntilTerminated, ResultCode) or (ResultCode <> 0) then
    RaiseException('SCTA could not remove the saved settings or passphrase. Retry the uninstall or choose to keep the saved data.');
end;
