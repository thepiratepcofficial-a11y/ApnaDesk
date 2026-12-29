#define MyAppName "ApnaDesk"
#define MyAppVersion "0.1.0"
#define MyAppExeName "ApnaDesk.exe"
[Setup]
AppId={{APNADSK-0001-4000-8000-000000000001}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
DefaultDirName={autopf}\ApnaDesk
DefaultGroupName=ApnaDesk
OutputDir=Output
OutputBaseFilename=ApnaDesk-Setup
SetupIconFile=apnadesk.ico
Compression=lzma2
SolidCompression=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts:"
Name: "startupicon"; Description: "Start ApnaDesk automatically with Windows"; GroupDescription: "Startup:"
[Files]
Source: "payload\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion
[Icons]
Name: "{group}\ApnaDesk"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\ApnaDesk"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon
Name: "{commonstartup}\ApnaDesk"; Filename: "{app}\{#MyAppExeName}"; Tasks: startupicon
[Run]
Filename: "{app}\{#MyAppExeName}"; Parameters: "--install-service"; Flags: runhidden waituntilterminated
Filename: "{app}\{#MyAppExeName}"; Description: "Launch ApnaDesk"; Flags: nowait postinstall skipifsilent
[UninstallRun]
Filename: "{app}\{#MyAppExeName}"; Parameters: "--uninstall-service"; Flags: runhidden waituntilterminated; RunOnceId: "RemoveService"
