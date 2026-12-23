#define AppName "rsenv"
#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

[Setup]
AppId={{A7DAD37D-4655-4D4F-8CF7-E7A4239A17D9}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=caolib
DefaultDirName={autopf}\rsenv
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=rsenv-{#AppVersion}-setup-x64
SetupIconFile=..\assets\logo.ico
UninstallDisplayIcon={app}\rsenv.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\rsenv.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "installation.txt"; DestDir: "{app}"; DestName: "rsenv-installation"; Flags: ignoreversion

[Icons]
Name: "{group}\rsenv"; Filename: "{app}\rsenv.exe"
Name: "{group}\{cm:UninstallProgram,{#AppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\rsenv"; Filename: "{app}\rsenv.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\rsenv.exe"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
