; Inno Setup 6 script. Build: ISCC.exe "Fotarka.iss"
#define Version "1.17.1"
; Where build.ps1 puts the finished program.
#define Program "..\dist\Fotarka"
[Setup]
; A version that is installed separately has an identity, a folder and a name of its own.
AppId={code:Identity}
UsePreviousLanguage=no
UsePreviousPrivileges=no
AppName=Fotarka
AppVersion={#Version}
AppVerName=Fotarka {#Version}
VersionInfoVersion={#Version}.0
DefaultDirName={autopf}\{code:OwnName}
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
UninstallDisplayName={code:OwnName}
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
en.Associate=Open .fka files with a double-click, show their thumbnails, and add Fotarka to the right-click menu
fr.Associate=Ouvrir les fichiers .fka par double-clic, afficher leurs miniatures et ajouter Fotarka au menu du clic droit
en.Drag=Drag .fka files from Explorer into Lightroom and other programs (a small helper program starts with Windows)
fr.Drag=Glisser les fichiers .fka de l'Explorateur vers Lightroom et d'autres programmes (un petit assistant démarre avec Windows)
en.Path=Add the fka command to the PATH (for scripts)
fr.Path=Ajouter la commande fka au PATH (pour les scripts)
en.Found=Fotarka %1 is installed. What do you want to do?
fr.Found=Fotarka %1 est installé. Que voulez-vous faire ?
en.FoundText=Your options, statistics and .fka files are kept either way.
fr.FoundText=Vos options, vos statistiques et vos fichiers .fka sont conservés dans les deux cas.
en.Replace=Update it to %1%nThe new version replaces the old one.
fr.Replace=Le mettre à jour vers la version %1%nLa nouvelle version remplace l'ancienne.
en.Older=Replace it with %1%nThis version is older than the installed one.
fr.Older=Le remplacer par la version %1%nCette version est plus ancienne que celle installée.
en.Beside=Install %1 separately%nYou keep both versions and choose which one Windows uses.
fr.Beside=Installer la version %1 séparément%nVous gardez les deux versions et choisissez celle que Windows utilise.
en.UseThis=Which version should Windows use? Tick what this version (%1) should do. The other version keeps the rest. You can change this later in Tools > Versions and Windows.
fr.UseThis=Quelle version Windows doit-il utiliser ? Cochez ce que cette version (%1) doit faire. L'autre version garde le reste. Vous pourrez le modifier plus tard dans Tools > Versions and Windows.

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
Name: "{autoprograms}\{code:OwnName}"; Filename: "{app}\Fotarka.exe"
Name: "{autodesktop}\{code:OwnName}"; Filename: "{app}\Fotarka.exe"; Tasks: desktopicon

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
  Base = '{A3D94C17-52E8-4F0B-8C6D-7E19B2F5A048}';
  Uninstall = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\';

var
  Separate, Asked: Boolean;

// "/SEPARATE" on the command line does the same as the choice in the window.
function HasParam(Start: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if Pos(Start, Uppercase(ParamStr(I))) = 1 then Result := True;
end;

function IsSeparate: Boolean;
begin
  Result := Separate or HasParam('/SEPARATE');
end;

function Identity(Param: String): String;
begin
  Result := Base;
  if IsSeparate then Result := Base + ' {#Version}';
end;

function OwnName(Param: String): String;
begin
  Result := 'Fotarka';
  if IsSeparate then Result := 'Fotarka {#Version}';
end;

// The version that would be updated, for everyone or only for this user. Nothing if there is none.
function Installed(Root: Integer): String;
begin
  if not RegQueryStringValue(Root, Uninstall + Base + '_is1', 'DisplayVersion', Result) then Result := '';
end;

// The other kind of installation needs, or doesn't need, administrator rights: this starts the setup again for that one.
function StartAgain(Kind: String): Boolean;
var
  Code, I: Integer;
  Params: String;
begin
  Params := Kind;
  for I := 1 to ParamCount do
    if (Pos('/SL5', Uppercase(ParamStr(I))) <> 1) and (Pos('/SPAWNWND', Uppercase(ParamStr(I))) <> 1) and (Pos('/NOTIFYWND', Uppercase(ParamStr(I))) <> 1) then
      Params := Params + ' "' + ParamStr(I) + '"';
  if Kind = '/CURRENTUSER' then
    Result := ExecAsOriginalUser(ExpandConstant('{srcexe}'), Params, '', SW_SHOW, ewNoWait, Code)
  else
    Result := ShellExec('', ExpandConstant('{srcexe}'), Params, '', SW_SHOW, ewNoWait, Code);
end;

function InitializeSetup: Boolean;
var
  Here, Other, Old, Update: String;
  This, Now: Int64;
begin
  Result := True;
  if IsSeparate then exit;
  if IsAdminInstallMode then begin
    Here := Installed(HKLM); Other := Installed(HKCU);
  end else begin
    Here := Installed(HKCU); Other := Installed(HKLM);
  end;
  Old := Here;
  if Old = '' then Old := Other;
  // The same version again repairs it. A setup without windows updates.
  if (Old = '') or WizardSilent or (Here = '{#Version}') then exit;
  Update := FmtMessage(CustomMessage('Replace'), ['{#Version}']);
  if StrToVersion(Old, Now) and StrToVersion('{#Version}', This) and (ComparePackedVersion(Now, This) > 0) then
    Update := FmtMessage(CustomMessage('Older'), ['{#Version}']);
  case TaskDialogMsgBox(FmtMessage(CustomMessage('Found'), [Old]), CustomMessage('FoundText'), mbConfirmation, MB_YESNOCANCEL, [Update, FmtMessage(CustomMessage('Beside'), ['{#Version}'])], 0) of
    IDYES:
      if Here = '' then begin
        if IsAdminInstallMode then Result := not StartAgain('/CURRENTUSER') else Result := not StartAgain('/ALLUSERS');
      end;
    IDNO: Separate := True;
  else
    Result := False;
  end;
end;

// A second version leaves Windows with the first one, unless something is ticked.
procedure CurPageChanged(Page: Integer);
begin
  if (Page = wpSelectTasks) and IsSeparate and not Asked then begin
    Asked := True;
    WizardForm.SelectTasksLabel.Caption := FmtMessage(CustomMessage('UseThis'), ['{#Version}']);
    if not HasParam('/TASKS=') then WizardSelectTasks('!associate,!drag,!path');
  end;
end;

function PathRoot: Integer;
begin
  if IsAdminInstallMode then Result := HKEY_LOCAL_MACHINE else Result := HKEY_CURRENT_USER;
end;

function PathKey: String;
begin
  if IsAdminInstallMode then Result := MachinePath else Result := 'Environment';
end;

// Another version that is in the PATH would be found first.
procedure RemoveOthers(Own: String);
var
  Old, New, Rest, Item: String;
  I: Integer;
begin
  if not RegQueryStringValue(PathRoot, PathKey, 'Path', Old) then exit;
  Rest := Old + ';';
  New := '';
  while Rest <> '' do begin
    I := Pos(';', Rest);
    Item := Copy(Rest, 1, I - 1);
    Delete(Rest, 1, I);
    if (Item = '') or (CompareText(Item, Own) = 0) or not FileExists(AddBackslash(Item) + 'fka.exe')
        or not (FileExists(AddBackslash(Item) + 'Fotarka.exe') or FileExists(AddBackslash(Item) + '..\Fotarka.exe')) then
      New := New + Item + ';';
  end;
  New := Copy(New, 1, Length(New) - 1);
  if New <> Old then RegWriteExpandStringValue(PathRoot, PathKey, 'Path', New);
end;

procedure ChangePath(Add: Boolean);
var
  Old, New, Item: String;
begin
  Item := ExpandConstant('{app}\cli');
  if Add then RemoveOthers(Item);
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
  if not RegQueryStringValue(HKCU, 'Software\Classes\Directory\shell\Fotarka\shell\1\command', '', Menu) then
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
