; Installateur Windows (Inno Setup 6) — produit dist\Reemote-Setup.exe
; Compilation : ISCC.exe /DAppVersion=2026.11.30.0 packaging\windows\reemote.iss

#define AppName "Reemote"
#ifndef AppVersion
  #define AppVersion "2026.11.30.0"
#endif

[Setup]
AppId={{8E0B6B3C-5F4C-4F21-9C3E-6E1B2D7A9C41}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppName}
DefaultDirName={autopf}\Reemote
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
DisableDirPage=auto
OutputDir=..\..\dist
OutputBaseFilename=Reemote-Setup
SetupIconFile=..\..\assets\icon.ico
UninstallDisplayIcon={app}\reemote.exe
UninstallDisplayName={#AppName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=force

[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\..\target\release\reemote.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\reemote.exe"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\reemote.exe"; Tasks: desktopicon

[Run]
; Autorise les connexions entrantes (réseaux privés et publics : Windows 11 classe souvent le Wi-Fi de la maison en « public »).
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""Reemote"""; Flags: runhidden
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall add rule name=""Reemote"" dir=in action=allow program=""{app}\reemote.exe"" enable=yes profile=private,public"; Flags: runhidden
Filename: "{app}\reemote.exe"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent runasoriginaluser

[UninstallRun]
Filename: "{app}\reemote.exe"; Parameters: "uninstall-cleanup"; Flags: runhidden waituntilterminated; RunOnceId: "nettoyage"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""Reemote"""; Flags: runhidden; RunOnceId: "parefeu"

[Code]
// Arrête l'hôte en arrière-plan avant de remplacer le fichier (mise à jour).
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM reemote.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Result := '';
end;
