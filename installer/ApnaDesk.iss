#define MyAppName "ApnaDesk"
#ifndef MyAppVersion
  #error Pass the version: ISCC /DMyAppVersion=x.y.z installer\ApnaDesk.iss
#endif
#define MyAppExeName "ApnaDesk.exe"
#define MyAppUrl "https://github.com/thepiratepcofficial-a11y/ApnaDesk"

; The workflow passes these only when they are ready:
;   /DSignedUninstDir=...  a folder for the signed uninstaller
;   /DStoreUrl=...         the Microsoft Store page, named in the "blocked" message

[Setup]
#ifdef SignedUninstDir
SignedUninstaller=yes
SignedUninstallerDir={#SignedUninstDir}
#endif
; Never change AppId: it is how Windows knows a new version is an upgrade.
AppId={{APNADSK-0001-4000-8000-000000000001}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppName}
AppPublisherURL={#MyAppUrl}
AppSupportURL={#MyAppUrl}/issues
VersionInfoVersion={#MyAppVersion}
VersionInfoProductTextVersion={#MyAppVersion}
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
; After each sign-in ApnaDesk starts only as the icon at the clock, without a window.
; Same name as the shortcut that the app itself makes, so there is never a second one.
Name: "{commonstartup}\ApnaDesk Tray"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--tray"

[Run]
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""ApnaDesk Service"""; Flags: runhidden waituntilterminated
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall add rule name=""ApnaDesk Service"" dir=in action=allow program=""{app}\{#MyAppExeName}"" enable=yes"; Flags: runhidden waituntilterminated
; The service is started in the code below, where a failure can be explained.
Filename: "{app}\{#MyAppExeName}"; Description: "Launch ApnaDesk"; Flags: nowait postinstall skipifsilent; Check: CanLaunch

[UninstallRun]
Filename: "{app}\{#MyAppExeName}"; Parameters: "--uninstall-service"; Flags: runhidden waituntilterminated; RunOnceId: "RemoveService"
; In case Windows does not let ApnaDesk.exe run, the service must still go.
Filename: "{sys}\sc.exe"; Parameters: "stop ApnaDesk"; Flags: runhidden waituntilterminated; RunOnceId: "StopServiceFallback"
Filename: "{sys}\sc.exe"; Parameters: "delete ApnaDesk"; Flags: runhidden waituntilterminated; RunOnceId: "RemoveServiceFallback"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""ApnaDesk Service"""; Flags: runhidden waituntilterminated; RunOnceId: "RemoveFirewall"

[Code]
var
  Blocked: Boolean;

function SetErrorMode(Mode: LongWord): LongWord;
  external 'SetErrorMode@kernel32.dll stdcall setuponly';

// Windows refused the file itself: Smart App Control, a company policy or an antivirus.
function IsPolicyCode(Code: Integer): Boolean;
begin
  case Code of
    225, 226, 577, 1260, 4551..4583: Result := True;     // Windows error codes
    -1058471934, -1073740760, -1073739514: Result := True; // C0E90002, C0000428, C0000906
  else
    Result := False;
  end;
end;

function BlockedText(Code: Integer): String;
begin
  Result :=
    'Windows does not allow this ApnaDesk release to run on this PC (code ' + IntToStr(Code) + ').' + #13#10#13#10 +
    'Windows 11 Smart App Control only allows apps that it already knows or that have a trusted digital signature. ' +
    'Please keep Smart App Control on: it protects your PC.' + #13#10#13#10 +
#ifdef StoreUrl
    'Install ApnaDesk from Microsoft Store instead:' + #13#10 + '{#StoreUrl}';
#else
    'Tell the person who asked you to install ApnaDesk: "Smart App Control blocked it, code ' + IntToStr(Code) + '".';
#endif
end;

// Starts the new ApnaDesk once from the temporary folder, only to print its version.
// This loads ApnaDesk.exe and its DLLs, so a block shows up before anything is changed,
// and an older ApnaDesk that works is not replaced by one that cannot run.
function NewVersionBlocked(var Code: Integer): Boolean;
var
  Started: Boolean;
  OldMode: LongWord;
begin
  Result := False;
  try
    ExtractTemporaryFiles('{app}\*.exe');
    ExtractTemporaryFiles('{app}\*.dll');
  except
    Log('Check skipped: ' + GetExceptionMessage);
    Exit;
  end;
  OldMode := SetErrorMode($8003); // no "Bad Image" boxes from the check
  Started := Exec(ExpandConstant('{tmp}') + '\{app}\{#MyAppExeName}', '--version', '', SW_HIDE, ewWaitUntilTerminated, Code);
  SetErrorMode(OldMode);
  Log('Check: started=' + IntToStr(Ord(Started)) + ' code=' + IntToStr(Code));
  // Inno Setup really names the folder "{app}" here.
  // 1: ApnaDesk.exe ran, but Windows did not load librustdesk.dll.
  Result := IsPolicyCode(Code) or (Started and (Code = 1));
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Result := '';
  if NewVersionBlocked(Code) then begin
    Result := BlockedText(Code) + #13#10#13#10 + 'Nothing was installed or changed.';
    Exit;
  end;
  // The running service locks ApnaDesk.exe and its DLLs, so stop it first.
  // Windows would start a service that is ended below again, in the middle of the copy.
  Exec(ExpandConstant('{sys}\sc.exe'), 'failure ApnaDesk reset= 0 actions= ""', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Exec(ExpandConstant('{sys}\net.exe'), 'stop ApnaDesk', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /T /IM ApnaDesk.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Sleep(1000);
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Code: Integer;
  Started: Boolean;
begin
  if CurStep <> ssPostInstall then Exit;
  Started := Exec(ExpandConstant('{app}\{#MyAppExeName}'), '--install-service', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Log('Service: started=' + IntToStr(Ord(Started)) + ' code=' + IntToStr(Code));
  if Started and (Code = 0) then begin
    // Only the icon at the clock. The window opens after "Finish", if its box is ticked.
    ExecAsOriginalUser(ExpandConstant('{app}\{#MyAppExeName}'), '--tray', '', SW_SHOWNORMAL, ewNoWait, Code);
    Exit;
  end;
  Blocked := True;
  if IsPolicyCode(Code) or (Started and (Code = 1)) then
    SuppressibleMsgBox(BlockedText(Code) + #13#10#13#10 + 'You can remove ApnaDesk in Settings > Apps.', mbError, MB_OK, IDOK)
  else
    SuppressibleMsgBox('ApnaDesk was copied, but its service did not start (code ' + IntToStr(Code) + ').' + #13#10#13#10 +
      'Restart the PC and run this setup again. If it happens again, send this code to your technician.', mbError, MB_OK, IDOK);
end;

// An upgrade never comes here. Somebody who removes the old version by hand first
// would lose the saved technicians, so ask. Without an answer they are deleted:
// access must not come back by itself with a later install.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  List: String;
  Text: AnsiString;
begin
  if CurUninstallStep <> usPostUninstall then Exit;
  List := ExpandConstant('{win}\ServiceProfiles\LocalService\AppData\Roaming\ApnaDesk\config\apnadesk-access');
  if LoadStringFromFile(List + '.json', Text) and (Pos('"key"', String(Text)) > 0) and
     (SuppressibleMsgBox('This PC has saved technicians, who can connect without asking.' + #13#10#13#10 +
      'Keep them for when you install ApnaDesk again? Choose No if you are not sure.',
      mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES) then Exit;
  DeleteFile(List + '.json');
  DeleteFile(List + '.part');
  DeleteFile(List + '.log');
end;

function CanLaunch: Boolean;
begin
  Result := not Blocked;
end;
