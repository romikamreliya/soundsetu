; Inno Setup 6: iscc /DVersion=0.1.1 installers\windows\soundsetu.iss
; Needs a finished "flutter build windows --release". The result is dist\SoundSetu-0.1.1-Setup.exe.
#ifndef Version
  #error Call it with /DVersion=1.2.3
#endif

[Setup]
AppId={{6B0B6C5E-5B0E-4D55-9C2B-9C6B7C3C0A51}
AppName=SoundSetu
AppVersion={#Version}
AppVerName=SoundSetu {#Version}
AppPublisher=romikamreliya
AppPublisherURL=https://romikamreliya.github.io/soundsetu/
AppSupportURL=https://github.com/romikamreliya/soundsetu/issues
VersionInfoVersion={#Version}
LicenseFile=..\..\LICENSE
; for this user only, so nobody needs an administrator
PrivilegesRequired=lowest
DefaultDirName={autopf}\SoundSetu
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableReadyPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
SetupIconFile=..\..\app\windows\runner\resources\app_icon.ico
UninstallDisplayIcon={app}\soundsetu.exe
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\..\dist
OutputBaseFilename=SoundSetu-{#Version}-Setup
; "--quit" below ends the app in the right way
CloseApplications=no

[Tasks]
Name: desktop; Description: "Put an icon on the desktop"

[InstallDelete]
; files of an older version
Type: filesandordirs; Name: "{app}\data"

[Files]
Source: "..\..\app\build\windows\x64\runner\Release\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{autoprograms}\SoundSetu"; Filename: "{app}\soundsetu.exe"
Name: "{autodesktop}\SoundSetu"; Filename: "{app}\soundsetu.exe"; Tasks: desktop

[Run]
Filename: "{app}\soundsetu.exe"; Description: "Open SoundSetu"; Flags: nowait postinstall

[UninstallDelete]
; settings and the key of this PC: paired phones are forgotten
Type: filesandordirs; Name: "{userappdata}\SoundSetu"

[Code]
// "--quit": the app gives the microphone and the speaker back to Windows before it ends.
procedure RunApp(What: String);
var
  Code: Integer;
begin
  if FileExists(ExpandConstant('{app}\soundsetu.exe')) then
    Exec(ExpandConstant('{app}\soundsetu.exe'), What, '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  RunApp('--quit');
  Result := '';
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then
  begin
    RunApp('--quit');
    // the microphone of VB-CABLE gets its own name back
    RunApp('--leave');
    // "Start with Windows"
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'SoundSetu');
  end;
end;
