#define BuiltExe "Winhance_Rust_Fase27.18.exe"
; The installed name never changes, so shortcuts keep working after an update.
#define AppExe "Winhance_Energia.exe"
[Setup]
AppId=renafcampos27.WinhanceEnergy
AppName=Winhance Energia (renafcampos27)
AppVersion=26.06.12.27.18
AppPublisher=renafcampos27
AppPublisherURL=https://github.com/renafcampos27/Winhance
AppUpdatesURL=https://github.com/renafcampos27/Winhance/releases
DefaultDirName={localappdata}\Programs\Winhance-Energy
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\artifacts\stage27.18
OutputBaseFilename=Instalar_Winhance_Rust_Fase27.18
SetupIconFile=..\src\Winhance.Rust.Power\src\shell\winhance.ico
UninstallDisplayIcon={app}\{#AppExe}
WizardStyle=modern
DisableProgramGroupPage=yes
CloseApplications=no
Compression=lzma2
[Languages]
Name: "pt"; MessagesFile: "compiler:Languages\Portuguese.isl"
[Tasks]
Name: "startup"; Description: "Iniciar na área de notificação ao entrar no Windows e migrar o atalho anterior do Winhance"
[Files]
Source: "..\artifacts\stage27.18\{#BuiltExe}"; DestDir: "{app}"; DestName: "{#AppExe}"; Flags: ignoreversion
[Icons]
Name: "{userprograms}\Winhance Energia"; Filename: "{app}\{#AppExe}"
[Run]
Filename: "{app}\{#AppExe}"; Description: "Abrir Winhance Energia"; Flags: nowait postinstall skipifsilent
[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  Entry = 'Winhance Rust Energy';
  StateKey = 'Software\renafcampos27\WinhanceEnergy';
function LinkPath: String;
begin
  Result := ExpandConstant('{userstartup}\Winhance.lnk');
end;
function SavedLink: String;
begin
  Result := ExpandConstant('{localappdata}\Winhance\EnergyStartup\Previous.lnk');
end;
function CommandLine: String;
begin
  Result := ExpandConstant('"{app}\{#AppExe}" --native-logon');
end;
function LegacyLink: Boolean;
var
  Shell, L: Variant;
  Args, Target: String;
begin
  Result := False;
  try
    Shell := CreateOleObject('WScript.Shell');
    L := Shell.CreateShortcut(LinkPath);
    Args := L.Arguments;
    Target := L.TargetPath;
    Result := (CompareText(Target, ExpandConstant('{sys}\schtasks.exe')) = 0)
      and (Pos('/RUN /TN "WINHANCE_ELEVATEDRESIDENT_S-1-', Uppercase(Args)) = 1);
  except
    Log(GetExceptionMessage);
  end;
end;
function Version(Index: Integer): String;
begin
  case Index of
    0: Result := '14';
    1: Result := '15';
    2: Result := '16';
    3: Result := '17';
    4: Result := '18';
    5: Result := '19';
    6: Result := '20';
    7: Result := '23';
    8: Result := '23.1';
    9: Result := '23.2';
    10: Result := '23.3';
    11: Result := '24';
    12: Result := '25';
    13: Result := '25.1';
    14: Result := '26';
    15: Result := '26.1';
    16: Result := '27';
    17: Result := '27.1';
    18: Result := '27.2';
    19: Result := '27.3';
    20: Result := '27.4';
    21: Result := '27.5';
    22: Result := '27.6';
    23: Result := '27.7';
    24: Result := '27.8';
    25: Result := '27.9';
    26: Result := '27.10';
    27: Result := '27.11';
    28: Result := '27.12';
    29: Result := '27.13';
    30: Result := '27.14';
    31: Result := '27.15';
    32: Result := '27.16';
    33: Result := '27.17';
  else
    Result := '';
  end;
end;
{ An entry that an earlier version of this program wrote. }
function EarlierEntry(Entry: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  I := 0;
  while Version(I) <> '' do begin
    if Pos('WINHANCE_RUST_FASE' + Version(I) + '.EXE" --NATIVE-LOGON', Uppercase(Entry)) > 0 then Result := True;
    I := I + 1;
  end;
end;
function WindowClass(Index: Integer): String;
begin
  { The window comes first. It saves the field in use before it closes. }
  case Index of
    0: Result := 'WinhanceStage23Shell';
    1: Result := 'WinhanceStage20Shell';
    2: Result := 'WinhanceStage19Shell';
    3: Result := 'WinhanceStage18Shell';
    4: Result := 'WinhanceStage17Shell';
    5: Result := 'WinhanceStage16Shell';
    6: Result := 'WinhanceStage15Shell';
    7: Result := 'WinhanceRustResidentV1';
  else
    Result := '';
  end;
end;
{ Asks Winhance to close, the same way as Sair in its menu. }
function CloseWinhance: Boolean;
var
  I, Tries: Integer;
  Found: Boolean;
begin
  Result := True;
  Found := False;
  I := 0;
  while WindowClass(I) <> '' do begin
    if FindWindowByClassName(WindowClass(I)) <> 0 then begin
      Found := True;
      PostMessage(FindWindowByClassName(WindowClass(I)), 16, 0, 0);
      Tries := 0;
      while (FindWindowByClassName(WindowClass(I)) <> 0) and (Tries < 50) do begin
        Sleep(100);
        Tries := Tries + 1;
      end;
      if FindWindowByClassName(WindowClass(I)) <> 0 then begin
        Result := False;
        Exit;
      end;
    end;
    I := I + 1;
  end;
  { The file stays locked for a moment after the window is gone. }
  if Found then Sleep(500);
end;
{ Removes the programs of earlier versions, except one that still starts with Windows. }
procedure RemoveEarlier;
var
  I: Integer;
  Current, Name: String;
begin
  Current := '';
  RegQueryStringValue(HKCU, RunKey, Entry, Current);
  I := 0;
  while Version(I) <> '' do begin
    Name := 'Winhance_Rust_Fase' + Version(I) + '.exe';
    if Pos(Uppercase(Name), Uppercase(Current)) = 0 then DeleteFile(ExpandConstant('{app}\') + Name);
    I := I + 1;
  end;
end;
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Old: String;
begin
  Result := '';
  if not CloseWinhance then
    Result := 'O Winhance não fechou. Feche a janela, escolha Sair no ícone da área de notificação e tente de novo.'
  else if WizardIsTaskSelected('startup') then begin
    if Length(CommandLine) >= 260 then Result := 'Escolha uma pasta com um caminho mais curto.'
    else if FileExists(LinkPath) and (FileExists(SavedLink) or not LegacyLink) then
      Result := 'O atalho de arranque não foi reconhecido ou já existe uma cópia. Volte atrás e desmarque o arranque para instalar sem o alterar.'
    else if RegQueryStringValue(HKCU, RunKey, Entry, Old) and (Old <> CommandLine) and not EarlierEntry(Old) then
      Result := 'Já existe outra entrada de arranque. Desmarque a migração para a manter.';
  end;
end;
procedure CurStepChanged(Step: TSetupStep);
var
  Old, Actual: String;
  Moved, Registered: Boolean;
begin
  if Step = ssDone then RemoveEarlier;
  if (Step <> ssPostInstall) or not WizardIsTaskSelected('startup') then Exit;
  Moved := False;
  Old := '';
  RegQueryStringValue(HKCU, RunKey, Entry, Old);
  if (Old <> '') and (Old <> CommandLine) and
    not (EarlierEntry(Old) and (Pos(Uppercase(ExpandConstant('"{app}\')), Uppercase(Old)) = 1)) then
    if not RegWriteStringValue(HKCU, StateKey, 'PreviousRun', Old) then begin
      SuppressibleMsgBox('Não foi possível guardar a entrada anterior. Arranque inalterado.',mbError,MB_OK,IDOK);
      Exit;
    end;
  if FileExists(LinkPath) then begin
    if LegacyLink and not FileExists(SavedLink) and ForceDirectories(ExtractFileDir(SavedLink)) then
      Moved := RenameFile(LinkPath, SavedLink);
    if not Moved then begin
      SuppressibleMsgBox('Não foi possível migrar o atalho. Manteve-se o arranque anterior.',mbError,MB_OK,IDOK);
      Exit;
    end;
  end;
  Registered := RegWriteStringValue(HKCU, RunKey, Entry, CommandLine) and
    RegQueryStringValue(HKCU, RunKey, Entry, Actual) and (Actual = CommandLine);
  if Moved and Registered then
    Registered := RegWriteStringValue(HKCU, StateKey, 'MigratedShortcut', SavedLink);
  if not Registered then begin
    if Old <> '' then RegWriteStringValue(HKCU, RunKey, Entry, Old)
    else RegDeleteValue(HKCU, RunKey, Entry);
    if Moved then RenameFile(SavedLink, LinkPath);
    SuppressibleMsgBox('Falha ao confirmar o arranque. Verifique as Aplicações de arranque.',mbError,MB_OK,IDOK);
  end;
end;
procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Current, Previous: String;
begin
  if Step <> usPostUninstall then Exit;
  if RegQueryStringValue(HKCU, RunKey, Entry, Current) then begin
    if Current <> CommandLine then Exit;
    if RegQueryStringValue(HKCU,StateKey,'PreviousRun',Previous) then begin
      if not RegWriteStringValue(HKCU,RunKey,Entry,Previous) then Exit;
    end else RegDeleteValue(HKCU, RunKey, Entry);
  end;
  if RegQueryStringValue(HKCU,StateKey,'MigratedShortcut',Previous) and (Previous = SavedLink) then begin
    if FileExists(SavedLink) and not FileExists(LinkPath) then begin
      if not RenameFile(SavedLink, LinkPath) then
        SuppressibleMsgBox('Não foi possível repor o atalho anterior.',mbError,MB_OK,IDOK)
      else RemoveDir(ExtractFileDir(SavedLink));
    end;
    RegDeleteValue(HKCU,StateKey,'MigratedShortcut');
  end;
  RegDeleteValue(HKCU,StateKey,'PreviousRun');
  RegDeleteKeyIfEmpty(HKCU,StateKey);
end;
