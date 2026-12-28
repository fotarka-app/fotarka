; Inno Setup 6 script. Build: ISCC.exe "Fotarka.iss"
#define Version "1.2.0"
; Where build.ps1 puts the finished program.
#define Program "..\dist\Fotarka"
[Setup]
AppId={{A3D94C17-52E8-4F0B-8C6D-7E19B2F5A048}
AppName=Fotarka
AppVersion={#Version}
AppVerName=Fotarka {#Version}
VersionInfoVersion={#Version}.0
DefaultDirName={autopf}\Fotarka
DefaultGroupName=Fotarka
DisableProgramGroupPage=yes
DisableWelcomePage=no
; For everyone on the server with administrator rights, or only for you without them.
PrivilegesRequired=admin
PrivilegesRequiredOverridesAllowed=dialog commandline
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.14393
OutputDir=.
OutputBaseFilename=Fotarka Setup {#Version}
SetupIconFile=..\source\app.ico
UninstallDisplayIcon={app}\Fotarka.exe
UninstallDisplayName=Fotarka
WizardStyle=modern
Compression=lzma2/ultra64
SolidCompression=yes
CloseApplications=yes
RestartApplications=no
ChangesAssociations=yes
ShowLanguageDialog=auto

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"

[CustomMessages]
en.Associate=Open .fka photos with a double-click, show their thumbnails, and add Fotarka to the right-click menu
fr.Associate=Ouvrir les photos .fka par double-clic afficher leurs miniatures et ajouter Fotarka au menu du clic droit
en.Drag=Drag .fka files from Explorer to Lightroom and other programs (a small helper starts with Windows)
fr.Drag=Glisser les fichiers .fka de l'Explorateur vers Lightroom et d'autres programmes (un petit assistant démarre avec Windows)
en.Path=Add the fka command to the PATH (for scripts)
fr.Path=Ajouter la commande fka au PATH (pour les scripts)

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "associate"; Description: "{cm:Associate}"
Name: "drag"; Description: "{cm:Drag}"
Name: "path"; Description: "{cm:Path}"; Flags: unchecked

[InstallDelete]
; Program files of the previous version. Settings and photos are elsewhere.
Type: filesandordirs; Name: "{app}\_internal"

[Files]
Source: "{#Program}\Fotarka.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Program}\_internal\*"; DestDir: "{app}\_internal"; Flags: ignoreversion recursesubdirs restartreplace uninsrestartdelete
Source: "{#Program}\fka.exe"; DestDir: "{app}\cli"; Flags: ignoreversion
Source: "{#Program}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Program}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Program}\docs\*"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#Program}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Fotarka"; Filename: "{app}\Fotarka.exe"
Name: "{autodesktop}\Fotarka"; Filename: "{app}\Fotarka.exe"; Tasks: desktopicon

[Run]
; As the person who started the setup: the association belongs to their account.
Filename: "{app}\_internal\fotarka-open.exe"; Parameters: "--register"; Flags: runasoriginaluser waituntilterminated; Tasks: associate
Filename: "{app}\_internal\fotarka-drag.exe"; Parameters: "--startup on"; Flags: runasoriginaluser waituntilterminated; Tasks: drag
Filename: "{app}\_internal\fotarka-drag.exe"; Flags: runasoriginaluser nowait; Tasks: drag
Filename: "{app}\Fotarka.exe"; Description: "{cm:LaunchProgram,Fotarka}"; Flags: postinstall nowait skipifsilent runasoriginaluser

[UninstallRun]
Filename: "{app}\_internal\fotarka-open.exe"; Parameters: "--clean"; Flags: waituntilterminated; RunOnceId: "clean"

[Code]
const
  MachinePath = 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment';

function PathRoot: Integer;
begin
  if IsAdminInstallMode then Result := HKEY_LOCAL_MACHINE else Result := HKEY_CURRENT_USER;
end;

function PathKey: String;
begin
  if IsAdminInstallMode then Result := MachinePath else Result := 'Environment';
end;

procedure ChangePath(Add: Boolean);
var
  Old, New, Item: String;
begin
  Item := ExpandConstant('{app}\cli');
  if not RegQueryStringValue(PathRoot, PathKey, 'Path', Old) then begin
    if not Add or RegValueExists(PathRoot, PathKey, 'Path') then exit;
    Old := '';
  end;
  New := ';' + Old + ';';
  if Add then begin
    if Pos(';' + Lowercase(Item) + ';', Lowercase(New)) > 0 then exit;
    if (Old <> '') and (Old[Length(Old)] <> ';') then Old := Old + ';';
    New := Old + Item;
  end else begin
    if Pos(';' + Lowercase(Item) + ';', Lowercase(New)) = 0 then exit;
    Delete(New, Pos(';' + Lowercase(Item) + ';', Lowercase(New)), Length(Item) + 1);
    New := Copy(New, 2, Length(New) - 2);
  end;
  RegWriteExpandStringValue(PathRoot, PathKey, 'Path', New);
end;

// The helper of the previous version would keep its files in use.
procedure StopHelper;
var
  Code: Integer;
begin
  if FileExists(ExpandConstant('{app}\_internal\fotarka-drag.exe')) then
    Exec(ExpandConstant('{app}\_internal\fotarka-drag.exe'), '--stop', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopHelper;
  Result := '';
end;

procedure CurStepChanged(Step: TSetupStep);
begin
  if (Step = ssPostInstall) and WizardIsTaskSelected('path') then ChangePath(True);
end;

// Only if .fka files open with this copy: another copy of the program keeps its own.
procedure Unregister;
var
  Command, Thumbs, Menu, Folder: String;
  Code: Integer;
begin
  Folder := Lowercase(ExpandConstant('{app}\_internal\'));
  RegQueryStringValue(HKCU, 'Software\Classes\Fotarka.File\shell\open\command', '', Command);
  RegQueryStringValue(HKCU, 'Software\Classes\CLSID\{B1E6C2A4-7D3F-4C58-9A21-5F0E8D6C3B72}\InprocServer32', '', Thumbs);
  RegQueryStringValue(HKCU, 'Software\Classes\Directory\shell\Fotarka\command', '', Menu);
  if (Pos(Folder, Lowercase(Command)) > 0) or (Pos(Folder, Lowercase(Menu)) > 0) or (Pos(Folder, Lowercase(Thumbs)) > 0) then
    Exec(ExpandConstant('{app}\_internal\fotarka-open.exe'), '--unregister', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Code: Integer;
begin
  if Step = usUninstall then begin
    ChangePath(False);
    // Planned work and the Lightroom plug-in, if they use this copy.
    Exec(ExpandConstant('{app}\Fotarka.exe'), '--goodbye', '', SW_HIDE, ewWaitUntilTerminated, Code);
    StopHelper;
    Exec(ExpandConstant('{app}\_internal\fotarka-drag.exe'), '--startup gone', '', SW_HIDE, ewWaitUntilTerminated, Code);
    Unregister;
  end;
end;
