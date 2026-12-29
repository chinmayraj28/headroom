; The Windows installer. Installs for the current user only, so it never asks for
; an administrator. Built by scripts/package-windows.ps1, which passes:
;   AppVersion  from Cargo.toml
;   Arch        x64 or arm64
;   SourceDir   folder holding Headroom.exe and LICENSE
;   OutputDir   where the setup program goes

#ifndef AppVersion
  #error Build this with scripts/package-windows.ps1
#endif

[Setup]
; Never change this: it is how an update finds the copy already installed.
AppId={{C6F30F0B-1D5A-4384-953C-9859D052D445}
AppName=Headroom
AppVersion={#AppVersion}
AppVerName=Headroom {#AppVersion}
AppPublisher=Headroom
AppPublisherURL=https://github.com/chinmayraj28/headroom
AppSupportURL=https://github.com/chinmayraj28/headroom/issues
AppUpdatesURL=https://github.com/chinmayraj28/headroom/releases/latest
VersionInfoVersion={#AppVersion}
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Headroom
DisableDirPage=yes
DisableProgramGroupPage=yes
MinVersion=10.0
#if Arch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#else
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif
OutputDir={#OutputDir}
OutputBaseFilename=Headroom-{#AppVersion}-windows-{#Arch}-setup
SetupIconFile=headroom.ico
UninstallDisplayIcon={app}\Headroom.exe
UninstallDisplayName=Headroom
LicenseFile={#SourceDir}\LICENSE
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=force
RestartApplications=no

[Tasks]
Name: "desktopicon"; Description: "Put an icon on the desktop"; Flags: unchecked
Name: "autostart"; Description: "Start Headroom in the tray when I sign in to Windows"; Flags: unchecked

[Files]
Source: "{#SourceDir}\Headroom.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Headroom"; Filename: "{app}\Headroom.exe"
Name: "{autodesktop}\Headroom"; Filename: "{app}\Headroom.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Headroom"; ValueData: """{app}\Headroom.exe"" --background"; Flags: uninsdeletevalue; Tasks: autostart
; The uninstaller removes the entry even if it was added by a later run of setup.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Headroom"; Flags: dontcreatekey uninsdeletevalue

[Run]
Filename: "{app}\Headroom.exe"; Description: "Open Headroom"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Settings, downloaded updates, and anything an in-app update left behind.
Type: filesandordirs; Name: "{localappdata}\Headroom"
Type: filesandordirs; Name: "{userappdata}\Headroom"
Type: files; Name: "{app}\Headroom.old.exe"
Type: files; Name: "{app}\Headroom.new.exe"
Type: dirifempty; Name: "{app}"

[Code]
// Headroom can be running with no window, in the tray, where Windows' own
// "close the program" request may not reach it.
procedure CloseHeadroom;
var
  ResultCode: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/f /im Headroom.exe', '', SW_HIDE,
    ewWaitUntilTerminated, ResultCode);
  // Give Windows a moment to let go of the file.
  Sleep(500);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  CloseHeadroom;
  Result := '';
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    CloseHeadroom;
end;
