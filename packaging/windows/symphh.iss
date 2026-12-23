; Inno Setup script for the sympHH installer.
; Built by the release workflow:  iscc /DAppVersion=0.0.2 packaging\windows\symphh.iss
;
; Installs for the current user only, with no administrator prompt, into a
; folder that user can write to. That is what lets sympHH update itself.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
; Windows also wants the version as plain numbers: 0.0.2-beta is 0.0.2 there.
#define Hyphen Pos("-", AppVersion)
#define AppNumbers Hyphen > 0 ? Copy(AppVersion, 1, Hyphen - 1) : AppVersion
; The same name the app gives itself (APP_IDENTITY in src/main.rs), so its
; window belongs to these shortcuts on the taskbar and in the media controls.
#define AppIdentity "io.github.symphh-rs.symphh"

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
; Drawn by packaging/make-icons.sh, for normal and high-resolution screens.
WizardImageFile=wizard-202.bmp,wizard-404.bmp
WizardSmallImageFile=wizard-small-58.bmp,wizard-small-116.bmp
; What the setup program itself says in its Properties.
VersionInfoVersion={#AppNumbers}
; The list of installed apps has a column for the version, so the name there is
; just the name. sympHH corrects that version after updating itself.
UninstallDisplayName=sympHH
UninstallDisplayIcon={app}\symphh.exe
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
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
; Their icon is the program's own, so it stays right when sympHH updates itself.
Name: "{autoprograms}\sympHH"; Filename: "{app}\symphh.exe"; AppUserModelID: "{#AppIdentity}"
Name: "{autodesktop}\sympHH"; Filename: "{app}\symphh.exe"; AppUserModelID: "{#AppIdentity}"; Tasks: desktopicon

[Run]
Filename: "{app}\symphh.exe"; Description: "Start sympHH"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; Left behind by sympHH's own updates.
Type: files; Name: "{app}\symphh.exe.old"
Type: files; Name: "{app}\symphh.exe.new"
