#ifndef HubVersion
  #define HubVersion "0.2.0"
#endif

[Setup]
AppId={{FD866195-FE0A-4182-A95C-E4EAAC1C783D}
AppName=Hub de periféricos
AppVersion={#HubVersion}
AppPublisher=Hub de periféricos
AppPublisherURL=https://github.com/liothehehehehe/hub-de-perifericos
DefaultDirName={localappdata}\Programs\Hub de periféricos
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\HUB.exe
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
MinVersion=10.0
CloseApplications=yes
RestartApplications=no
SetupIconFile=..\assets\hub.ico
OutputDir=..\dist
OutputBaseFilename=Hub-de-perifericos-Setup
Compression=lzma2
SolidCompression=yes

[Languages]
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
Name: "desktopicon"; Description: "Criar atalho na área de trabalho"
Name: "launchwithwindows"; Description: "Abrir o hub ao entrar no Windows"

[Files]
Source: "..\HUB.exe"; DestDir: "{app}"; Flags: ignoreversion

[InstallDelete]
Type: files; Name: "{userdesktop}\Hub de periféricos.lnk"; Tasks: not desktopicon
Type: files; Name: "{userstartup}\Hub de periféricos.lnk"; Tasks: not launchwithwindows

[Icons]
Name: "{userprograms}\Hub de periféricos"; Filename: "{app}\HUB.exe"; WorkingDir: "{app}"
Name: "{userdesktop}\Hub de periféricos"; Filename: "{app}\HUB.exe"; WorkingDir: "{app}"; Tasks: desktopicon
Name: "{userstartup}\Hub de periféricos"; Filename: "{app}\HUB.exe"; WorkingDir: "{app}"; Parameters: "--hub"; Tasks: launchwithwindows

[Run]
Filename: "{app}\HUB.exe"; Description: "Abrir o hub"; Flags: nowait postinstall skipifsilent
