; Installeur Windows de PlayNow (Inno Setup 6).
;
; Compilation : iscc /DAppVersion=1.0.0 /DSourceExe=..\..\target\release\playnow.exe packaging\windows\playnow.iss
;
; Par défaut, l'installation se fait pour l'utilisateur courant, sans droits administrateur.
; L'assistant propose aussi d'installer pour tous les utilisateurs.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceExe
  #define SourceExe "..\..\target\release\playnow.exe"
#endif
#ifndef OutputDir
  #define OutputDir "..\..\dist"
#endif

[Setup]
AppId={{6B0F3E8A-9C2D-4E57-A1B4-5D7C3F2E9A61}
AppName=PlayNow
AppVersion={#AppVersion}
AppVerName=PlayNow {#AppVersion}
AppPublisher=NayxYann
AppPublisherURL=https://github.com/NayxYann/PlayNow
AppSupportURL=https://github.com/NayxYann/PlayNow/issues
AppUpdatesURL=https://github.com/NayxYann/PlayNow/releases
VersionInfoVersion={#AppVersion}
VersionInfoDescription=Installeur de PlayNow
DefaultDirName={autopf}\PlayNow
DefaultGroupName=PlayNow
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir={#OutputDir}
OutputBaseFilename=PlayNow-Setup-{#AppVersion}
SetupIconFile=..\..\assets\playnow.ico
UninstallDisplayIcon={app}\playnow.exe
UninstallDisplayName=PlayNow
WizardStyle=modern
Compression=lzma2/ultra64
SolidCompression=yes
; Ferme PlayNow s'il tourne pendant une mise à jour ou une désinstallation.
CloseApplications=force
RestartApplications=no

[Languages]
Name: "french"; MessagesFile: "compiler:Languages\French.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#SourceExe}"; DestDir: "{app}"; DestName: "playnow.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\PlayNow"; Filename: "{app}\playnow.exe"
Name: "{autodesktop}\PlayNow"; Filename: "{app}\playnow.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\playnow.exe"; Description: "{cm:LaunchProgram,PlayNow}"; Flags: nowait postinstall skipifsilent

[Code]
// À la désinstallation, on retire le démarrage automatique que PlayNow a pu activer.
// Les réglages et la bibliothèque (dossier %APPDATA%\PlayNow) sont conservés.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Run', 'PlayNow');
end;
