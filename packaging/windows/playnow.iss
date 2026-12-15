; Installeur Windows de PlayNow (Inno Setup 6).
;
; Compilation : iscc /DAppVersion=1.0.0 /DSourceExe=..\..\target\release\playnow.exe packaging\windows\playnow.iss
;
; Par défaut, l'installation se fait pour l'utilisateur courant, sans droits administrateur.
; L'assistant propose aussi d'installer pour tous les utilisateurs.

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
; Version numérique du fichier (sans « -beta.1 ») : Windows n'accepte que des chiffres.
#ifndef FileVersion
  #define FileVersion AppVersion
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
VersionInfoVersion={#FileVersion}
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
; PlayNow est arrêté par le script ([Code]) avant une mise à jour ou une désinstallation.
CloseApplications=no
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
var
  RemoveData: Boolean;

// PlayNow peut tourner caché dans la zone de notification : il ne répond alors pas à la
// demande de fermeture de Windows. On l'arrête donc nous-mêmes avant d'installer ou de
// désinstaller.
procedure StopPlayNow();
var
  Code: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /T /IM playnow.exe', '', SW_HIDE,
    ewWaitUntilTerminated, Code);
  Sleep(500);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopPlayNow();
  Result := '';
end;

function InitializeUninstall(): Boolean;
begin
  StopPlayNow();
  RemoveData := SuppressibleMsgBox(
    'Supprimer aussi ta bibliothèque, tes jaquettes, tes réglages et le journal de PlayNow ?'
    + #13#10#13#10 + 'Choisis « Non » pour les garder en vue d''une réinstallation.',
    mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES;
  Result := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
  begin
    // Démarrage automatique que PlayNow a pu activer.
    RegDeleteValue(HKEY_CURRENT_USER, 'Software\Microsoft\Windows\CurrentVersion\Run', 'PlayNow');
    // Données de PlayNow (%APPDATA%\PlayNow) : bibliothèque, jaquettes, réglages, journal.
    if RemoveData then
      DelTree(ExpandConstant('{userappdata}\PlayNow'), True, True, True);
  end;
end;
