; Inno Setup script for the sympHH installer.
; Built by the release workflow:  iscc /DAppVersion=0.0.2 packaging\windows\symphh.iss
;
; Installs for the current user only, with no administrator prompt, into a
; folder that user can write to. That is what lets sympHH update itself.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif

[Setup]
AppId={{6B0B6C2E-7B1D-4E55-9E0B-5C3F2D0A51A7}
AppName=sympHH
AppVersion={#AppVersion}
AppPublisher=sympHH contributors
AppPublisherURL=https://github.com/symphh-rs/symphh-player
DefaultDirName={localappdata}\Programs\symphh
DefaultGroupName=sympHH
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile=..\..\LICENSE
SetupIconFile=symphh.ico
UninstallDisplayIcon={app}\symphh.ico
OutputDir=..\..\dist
OutputBaseFilename=symphh-{#AppVersion}-windows-x86_64-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked

[Files]
Source: "..\..\target\release\symphh.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "symphh.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\sympHH"; Filename: "{app}\symphh.exe"; IconFilename: "{app}\symphh.ico"
Name: "{autodesktop}\sympHH"; Filename: "{app}\symphh.exe"; IconFilename: "{app}\symphh.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\symphh.exe"; Description: "Start sympHH"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Left behind by sympHH's own updates.
Type: files; Name: "{app}\symphh.exe.old"
Type: files; Name: "{app}\symphh.exe.new"
