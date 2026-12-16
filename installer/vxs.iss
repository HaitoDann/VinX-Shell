; Installateur Windows de VXS (Inno Setup 6).
; Construit par la CI : iscc /DVersion=1.0.0-beta.1 /DExe=chemin\vxs.exe installer\vxs.iss
; Installation pour l'utilisateur seul : aucun droit administrateur demandé.

#ifndef Version
  #define Version "0.0.0"
#endif
#ifndef Exe
  #define Exe "..\target\release\vxs.exe"
#endif

[Setup]
AppId={{6B0F7C2E-5A41-4C8E-9D3B-2F1E7A9C4D10}
AppName=VXS
AppVersion={#Version}
AppVerName=VXS {#Version}
AppPublisher=VinX
AppPublisherURL=https://github.com/HaitoDann/VinX-Shell
DefaultDirName={localappdata}\Programs\VXS
DefaultGroupName=VXS
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=..\target\installer
OutputBaseFilename=VXS-Setup-{#Version}
Compression=lzma2
SolidCompression=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
ChangesEnvironment=yes
UninstallDisplayName=VXS (VinX Shell)
WizardStyle=modern

[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
fr.Ide=VXS — éditeur
en.Ide=VXS — editor
fr.Repl=VXS — terminal
en.Repl=VXS — terminal
fr.AddPath=Utiliser la commande vxs dans tous les terminaux (PATH)
en.AddPath=Use the vxs command in every terminal (PATH)
fr.Launch=Ouvrir l'éditeur VXS avec le script de démonstration
en.Launch=Open the VXS editor with the demo script

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "addpath"; Description: "{cm:AddPath}"

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "vxs.exe"; Flags: ignoreversion
Source: "..\examples\demo.vxs"; DestDir: "{userdocs}\VXS"; Flags: onlyifdoesntexist uninsneveruninstall
Source: "..\examples\*"; DestDir: "{userdocs}\VXS\exemples"; Flags: recursesubdirs onlyifdoesntexist uninsneveruninstall
Source: "..\docs\tutoriel.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\docs\depuis-bash.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "..\docs\en\*"; DestDir: "{app}\docs\en"; Flags: ignoreversion

[Icons]
Name: "{group}\{cm:Ide}"; Filename: "{app}\vxs.exe"; Parameters: "ide ""{userdocs}\VXS\demo.vxs"""; WorkingDir: "{userdocs}\VXS"
Name: "{group}\{cm:Repl}"; Filename: "{app}\vxs.exe"; WorkingDir: "{userdocs}\VXS"
Name: "{group}\{cm:UninstallProgram,VXS}"; Filename: "{uninstallexe}"
Name: "{userdesktop}\{cm:Ide}"; Filename: "{app}\vxs.exe"; Parameters: "ide ""{userdocs}\VXS\demo.vxs"""; WorkingDir: "{userdocs}\VXS"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{olddata};{app}"; Tasks: addpath; Check: NeedsAddPath(ExpandConstant('{app}'))

[Run]
Filename: "{app}\vxs.exe"; Parameters: "ide ""{userdocs}\VXS\demo.vxs"""; WorkingDir: "{userdocs}\VXS"; Description: "{cm:Launch}"; Flags: postinstall nowait skipifsilent

[Code]
function NeedsAddPath(Dir: string): Boolean;
var
  Path: string;
begin
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', Path) then
  begin
    Result := True;
    exit;
  end;
  Result := Pos(';' + Uppercase(Dir) + ';', ';' + Uppercase(Path) + ';') = 0;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Path, Dir: string;
  P: Integer;
begin
  if CurUninstallStep <> usPostUninstall then exit;
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', Path) then exit;
  Dir := ExpandConstant('{app}');
  P := Pos(';' + Uppercase(Dir), Uppercase(Path));
  if P > 0 then
  begin
    Delete(Path, P, Length(Dir) + 1);
    RegWriteExpandStringValue(HKCU, 'Environment', 'Path', Path);
  end;
end;
