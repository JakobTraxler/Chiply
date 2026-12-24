; Chiply - Installer-Skript fuer Inno Setup 6
; Aufruf: ISCC.exe /DMyAppVersion=0.8.0 installer\Chiply.iss   (Chiply.exe muss im Hauptordner liegen)
; Enthaelt nur Programm und Beispielteile - Projekte und Einstellungen liegen getrennt davon.

#ifndef MyAppVersion
  #define MyAppVersion "0.0.0"
#endif
#define MyAppName "Chiply"
#define MyAppExe  "Chiply.exe"

[Setup]
; Feste ID - NIE aendern, sonst erkennt Windows Updates nicht als dasselbe Programm
AppId={{6F0D5B1E-3C97-4E52-A8D4-71B2C9E05F36}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher=Jakob Traxler
AppPublisherURL=https://github.com/JakobTraxler/Chiply
; Installation nur fuer den aktuellen Benutzer -> keine Administratorrechte noetig
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
OutputDir=..\dist
OutputBaseFilename=Chiply-Setup
SetupIconFile=..\assets\Chiply.ico
UninstallDisplayIcon={app}\{#MyAppExe}
UninstallDisplayName={#MyAppName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Laufendes Chiply vor dem Update schliessen
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "de"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\Chiply.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\Testdateien\*"; DestDir: "{app}\Testdateien"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExe}"; Description: "{cm:LaunchProgram,{#MyAppName}}"; Flags: nowait postinstall skipifsilent
; Update aus Chiply heraus (still): danach gleich wieder starten
Filename: "{app}\{#MyAppExe}"; Flags: nowait runasoriginaluser; Check: IsChiplyUpdate

[UninstallDelete]
Type: files; Name: "{app}\chiply.log"

[Code]
function IsChiplyUpdate: Boolean;
begin
  Result := WizardSilent and (ExpandConstant('{param:CHIPLYUPDATE|0}') = '1');
end;
