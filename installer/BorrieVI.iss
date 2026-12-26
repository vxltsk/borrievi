; BorrieVI Windows Installer Script (Inno Setup 6)

#define MyAppName "BorrieVI"
#define MyAppVersion "1.0.11"
#define MyAppPublisher "BorrieVI"
#define MyAppExeName "BorrieVI.exe"
#define RootDir "C:\Users\borrie\scarlett-recomp"

[Setup]
AppId={{8E74A9D2-3B61-4F2C-9E55-B0441E6B0100}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={localappdata}\{#MyAppName}
DefaultGroupName={#MyAppName}
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
OutputDir={#RootDir}\installer
OutputBaseFilename=BorrieVI-Setup
SetupIconFile={#RootDir}\BorrieVI.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
Compression=lzma2/fast
SolidCompression=yes
WizardStyle=modern
ArchitecturesInstallIn64BitMode=x64compatible
ArchitecturesAllowed=x64compatible

[Languages]
Name: "dutch"; MessagesFile: "compiler:Languages\Dutch.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
; Main launcher & icon
Source: "{#RootDir}\BorrieVI.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#RootDir}\BorrieVI.ico"; DestDir: "{app}"; Flags: ignoreversion

; Core Scarlett runtime engine & libraries
Source: "{#RootDir}\runtime\scarlett-engine.exe"; DestDir: "{app}\runtime"; Flags: ignoreversion
Source: "{#RootDir}\runtime\SDL3.dll"; DestDir: "{app}\runtime"; Flags: ignoreversion
Source: "{#RootDir}\runtime\D3D12\*"; DestDir: "{app}\runtime\D3D12"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#RootDir}\runtime\dlss\*"; DestDir: "{app}\runtime\dlss"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#RootDir}\runtime\fsr\*"; DestDir: "{app}\runtime\fsr"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#RootDir}\runtime\mfg\*"; DestDir: "{app}\runtime\mfg"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#RootDir}\runtime\streamline\*"; DestDir: "{app}\runtime\streamline"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#RootDir}\runtime\shaders\*"; DestDir: "{app}\runtime\shaders"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#RootDir}\runtime\shader-replace\*"; DestDir: "{app}\runtime\shader-replace"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "{#RootDir}\runtime\ultrawide\*"; DestDir: "{app}\runtime\ultrawide"; Flags: ignoreversion recursesubdirs createallsubdirs skipifsourcedoesntexist

; NOTE: settings.ini is intentionally NOT bundled — BorrieVI auto-detects each
; user's GPU/VRAM on first launch and creates a tailored settings.ini for their PC
; without touching any existing settings.ini.

[Dirs]
Name: "{app}\runtime\data\7952987A\saves"
Name: "{app}\cache"

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\BorrieVI.ico"
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\BorrieVI.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppName, '&', '&&')}}"; Flags: nowait postinstall skipifsilent
