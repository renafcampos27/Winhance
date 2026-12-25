#define AppExe "Winhance_Rust_Fase23.2.exe"
[Setup]
AppId=renafcampos27.WinhanceEnergy
AppName=Winhance Energia (renafcampos27)
AppVersion=26.06.12.23.2
AppPublisher=renafcampos27
AppPublisherURL=https://github.com/renafcampos27/Winhance
AppUpdatesURL=https://github.com/renafcampos27/Winhance/releases
DefaultDirName={localappdata}\Programs\Winhance-Energy
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\artifacts\stage23.2
OutputBaseFilename=Instalar_Winhance_Rust_Fase23.2
SetupIconFile=..\src\Winhance.UI\Assets\AppIcons\winhance-rocket.ico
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
Source: "..\artifacts\stage23.2\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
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
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Old: String;
begin
  Result := '';
  if (FindWindowByClassName('WinhanceRustResidentV1') <> 0) or
     (FindWindowByClassName('WinhanceStage15Shell') <> 0) or
     (FindWindowByClassName('WinhanceStage16Shell') <> 0) or
     (FindWindowByClassName('WinhanceStage17Shell') <> 0) or
     (FindWindowByClassName('WinhanceStage18Shell') <> 0) or
     (FindWindowByClassName('WinhanceStage19Shell') <> 0) or
     (FindWindowByClassName('WinhanceStage20Shell') <> 0) or
     (FindWindowByClassName('WinhanceStage23Shell') <> 0) then
    Result := 'Feche o Winhance e escolha Sair no ícone da área de notificação antes de continuar.'
  else if WizardIsTaskSelected('startup') then begin
    if Length(CommandLine) >= 260 then Result := 'Escolha uma pasta com um caminho mais curto.'
    else if FileExists(LinkPath) and (FileExists(SavedLink) or not LegacyLink) then
      Result := 'O atalho de arranque não foi reconhecido ou já existe uma cópia. Volte atrás e desmarque o arranque para instalar sem o alterar.'
    else if RegQueryStringValue(HKCU, RunKey, Entry, Old) and (Old <> CommandLine) and
      (Pos('WINHANCE_RUST_FASE23.1.EXE" --NATIVE-LOGON',Uppercase(Old)) = 0) and
      (Pos('WINHANCE_RUST_FASE23.EXE" --NATIVE-LOGON',Uppercase(Old)) = 0) and
      (Pos('WINHANCE_RUST_FASE20.EXE" --NATIVE-LOGON',Uppercase(Old)) = 0) and
      (Pos('WINHANCE_RUST_FASE19.EXE" --NATIVE-LOGON',Uppercase(Old)) = 0) and
      (Pos('WINHANCE_RUST_FASE18.EXE" --NATIVE-LOGON',Uppercase(Old)) = 0) and
      (Pos('WINHANCE_RUST_FASE17.EXE" --NATIVE-LOGON',Uppercase(Old)) = 0) and
      (Pos('WINHANCE_RUST_FASE16.EXE" --NATIVE-LOGON',Uppercase(Old)) = 0) and
      (Pos('WINHANCE_RUST_FASE15.EXE" --NATIVE-LOGON',Uppercase(Old)) = 0) and
      (Pos('WINHANCE_RUST_FASE14.EXE" --NATIVE-LOGON',Uppercase(Old)) = 0) then
      Result := 'Já existe outra entrada de arranque. Desmarque a migração para a manter.';
  end;
end;
procedure CurStepChanged(Step: TSetupStep);
var
  Old, Actual: String;
  Moved, Registered: Boolean;
begin
  if (Step <> ssPostInstall) or not WizardIsTaskSelected('startup') then Exit;
  Moved := False;
  Old := '';
  RegQueryStringValue(HKCU, RunKey, Entry, Old);
  if (Old <> '') and (Old <> CommandLine) and
    (CompareText(Old, ExpandConstant('"{app}\Winhance_Rust_Fase23.1.exe" --native-logon')) <> 0) and
    (CompareText(Old, ExpandConstant('"{app}\Winhance_Rust_Fase23.exe" --native-logon')) <> 0) and
    (CompareText(Old, ExpandConstant('"{app}\Winhance_Rust_Fase20.exe" --native-logon')) <> 0) and
    (CompareText(Old, ExpandConstant('"{app}\Winhance_Rust_Fase19.exe" --native-logon')) <> 0) and
    (CompareText(Old, ExpandConstant('"{app}\Winhance_Rust_Fase18.exe" --native-logon')) <> 0) and
    (CompareText(Old, ExpandConstant('"{app}\Winhance_Rust_Fase17.exe" --native-logon')) <> 0) and
    (CompareText(Old, ExpandConstant('"{app}\Winhance_Rust_Fase16.exe" --native-logon')) <> 0) and
    (CompareText(Old, ExpandConstant('"{app}\Winhance_Rust_Fase15.exe" --native-logon')) <> 0) then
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
