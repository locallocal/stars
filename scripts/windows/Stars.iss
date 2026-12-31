; Compiled by build.ps1 with the exact, staged application directory.
[Setup]
AppId={{C8ACFE9B-D4FF-4B81-9FAD-B24BDF852321}
AppName=Stars
AppVersion={#AppVersion}
DefaultDirName={localappdata}\Programs\Stars
DefaultGroupName=Stars
UninstallDisplayIcon={app}\stars.exe
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
RestartApplications=no

[Files]
Source: "{#AppDir}\*"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Stars"; Filename: "{app}\stars.exe"; WorkingDir: "{userprofile}"
