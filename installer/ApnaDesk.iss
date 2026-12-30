#define MyAppName "ApnaDesk"
#ifndef MyAppVersion
  #error Pass the version: ISCC /DMyAppVersion=x.y.z installer\ApnaDesk.iss
#endif
#define MyAppExeName "ApnaDesk.exe"
#define MyAppUrl "https://github.com/thepiratepcofficial-a11y/ApnaDesk"

[Setup]
; Never change AppId: it is how Windows knows a new version is an upgrade.
AppId={{APNADSK-0001-4000-8000-000000000001}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppName}
AppPublisherURL={#MyAppUrl}
AppSupportURL={#MyAppUrl}/issues
VersionInfoVersion={#MyAppVersion}
LicenseFile=..\LICENCE
UninstallDisplayIcon={app}\{#MyAppExeName}
; The app looks for itself in Program Files\ApnaDesk, so do not offer a choice.
DefaultDirName={autopf}\ApnaDesk
DisableDirPage=yes
UsePreviousAppDir=no
DefaultGroupName=ApnaDesk
DisableProgramGroupPage=yes
OutputDir=Output
OutputBaseFilename=ApnaDesk-Setup
SetupIconFile=apnadesk.ico
Compression=lzma2
SolidCompression=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
CloseApplications=no

[Messages]
WindowsVersionNotSupported=ApnaDesk needs 64-bit Windows 10 or Windows 11.

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"

[InstallDelete]
; v0.1.0 put a second autostart entry here. The service already starts ApnaDesk.
Type: files; Name: "{commonstartup}\ApnaDesk.lnk"

[Files]
Source: "payload\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[Registry]
; This is where the app looks to see that it is installed. Without it the app
; may act as a portable copy and ask for "Accept and Elevate".
Root: HKLM; Subkey: "Software\ApnaDesk\InstallState\ApnaDesk"; ValueType: string; ValueName: "InstallLocation"; ValueData: "{app}"; Flags: uninsdeletekey

[Icons]
Name: "{group}\ApnaDesk"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\ApnaDesk"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Run]
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""ApnaDesk Service"""; Flags: runhidden waituntilterminated
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall add rule name=""ApnaDesk Service"" dir=in action=allow program=""{app}\{#MyAppExeName}"" enable=yes"; Flags: runhidden waituntilterminated
Filename: "{app}\{#MyAppExeName}"; Parameters: "--install-service"; Flags: runhidden waituntilterminated
Filename: "{app}\{#MyAppExeName}"; Description: "Launch ApnaDesk"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\{#MyAppExeName}"; Parameters: "--uninstall-service"; Flags: runhidden waituntilterminated; RunOnceId: "RemoveService"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""ApnaDesk Service"""; Flags: runhidden waituntilterminated; RunOnceId: "RemoveFirewall"

[Code]
// The running service locks ApnaDesk.exe and its DLLs, so stop it first.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Exec(ExpandConstant('{sys}\net.exe'), 'stop ApnaDesk', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /T /IM ApnaDesk.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Sleep(1000);
  Result := '';
end;
