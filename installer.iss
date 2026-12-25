[Setup]
AppId={{8F5E3A21-7D4C-4C93-9C41-2B4E1A6F8C10}}
AppName=FrameForge
AppVersion=1.0.0
AppPublisher=FrameForge
DefaultDirName={autopf}\FrameForge
DefaultGroupName=FrameForge
OutputDir=dist
OutputBaseFilename=FrameForge-Setup-1.0.0-x64
SetupIconFile=assets\icons\app_icon.ico
UninstallDisplayIcon={app}\FrameForge.exe
Compression=lzma2/fast
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ChangesAssociations=yes
WizardStyle=modern

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "dist\FrameForge\FrameForge.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\FrameForge\ffmpeg.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\FrameForge\ffprobe.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "dist\FrameForge\assets\*"; DestDir: "{app}\assets"; Excludes: "test\*"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "dist\FrameForge\models\README.txt"; DestDir: "{app}\models"; Flags: ignoreversion
Source: "dist\FrameForge\*.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\FrameForge"; Filename: "{app}\FrameForge.exe"; WorkingDir: "{app}"
Name: "{group}\Uninstall FrameForge"; Filename: "{uninstallexe}"
Name: "{autodesktop}\FrameForge"; Filename: "{app}\FrameForge.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Registry]
Root: HKA; Subkey: "Software\Classes\.ffproj"; ValueType: string; ValueName: ""; ValueData: "FrameForge.Project"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\FrameForge.Project"; ValueType: string; ValueName: ""; ValueData: "FrameForge Project"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\FrameForge.Project\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\FrameForge.exe,0"
Root: HKA; Subkey: "Software\Classes\FrameForge.Project\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\FrameForge.exe"" ""%1"""

[Run]
Filename: "{app}\FrameForge.exe"; Description: "{cm:LaunchProgram,FrameForge}"; Flags: nowait postinstall skipifsilent
