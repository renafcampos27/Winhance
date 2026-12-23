[CustomMessages]
LegacyManualRemoval=An installation with the previous Winhance identifier was found. Remove it through Windows Installed apps, then run this installer again.
LegacyConfirm=Setup can replace the previous Winhance installation with Winhance (renafcampos27). The settings saved in LocalAppData will be kept. Replace the previous installation?
LegacyRemovalFailed=Setup could not remove the previous Winhance installation. Check Installed apps in Windows and run setup again.
LegacyWrongFolder=Choose a separate folder for Winhance (renafcampos27).
portuguese.LegacyManualRemoval=Foi encontrada uma instalação com o identificador antigo do Winhance. Remove-a nas Aplicações instaladas do Windows e volta a executar este instalador.
portuguese.LegacyConfirm=O instalador pode substituir a instalação anterior pelo Winhance (renafcampos27). As preferências guardadas em LocalAppData serão mantidas. Queres substituir a instalação anterior?
portuguese.LegacyRemovalFailed=O instalador não conseguiu remover a instalação anterior. Verifica as Aplicações instaladas do Windows e volta a executar o instalador.
portuguese.LegacyWrongFolder=Escolhe uma pasta separada para o Winhance (renafcampos27).

[Code]
const
  LegacyUninstallKey = 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{29282B88-03C4-430E-8A41-CF14F8186AD8}_is1';
  ReparsePoint = $400;
  InvalidFileAttributes = $FFFFFFFF;

function LegacyFileAttributes(FileName: String): LongWord;
  external 'GetFileAttributesW@kernel32.dll stdcall';

function IsRegularLegacyPath(const Path: String): Boolean;
var
  Attributes: LongWord;
begin
  Attributes := LegacyFileAttributes(Path);
  Result := (Attributes <> InvalidFileAttributes) and ((Attributes and ReparsePoint) = 0);
end;

function PrepareForkInstall: String;
var
  LegacyDir, LegacyUninstaller, Value, TargetDir: String;
  ResultCode: Integer;
begin
  Result := '';
  LegacyDir := ExpandConstant('{commonpf64}\Winhance');
  TargetDir := RemoveBackslashUnlessRoot(ExpandFileName(ExpandConstant('{app}')));
  if CompareText(TargetDir, LegacyDir) = 0 then
  begin
    Result := CustomMessage('LegacyWrongFolder');
    Exit;
  end;

  if RegKeyExists(HKCU64, LegacyUninstallKey) or RegKeyExists(HKCU32, LegacyUninstallKey) or
     RegKeyExists(HKLM32, LegacyUninstallKey) then
  begin
    Result := CustomMessage('LegacyManualRemoval');
    Exit;
  end;

  if not RegKeyExists(HKLM64, LegacyUninstallKey) then
    Exit;

  // Only migrate the previous local fork installer from its standard Program Files path.
  Result := CustomMessage('LegacyManualRemoval');
  LegacyUninstaller := LegacyDir + '\unins000.exe';
  if WizardSilent() or not IsAdminInstallMode() or
     not RegQueryStringValue(HKLM64, LegacyUninstallKey, 'URLInfoAbout', Value) or
     (CompareText(Value, '{#ForkRepository}') <> 0) or
     not RegQueryStringValue(HKLM64, LegacyUninstallKey, 'URLUpdateInfo', Value) or
     (CompareText(Value, '{#ForkReleases}') <> 0) or
     not RegQueryStringValue(HKLM64, LegacyUninstallKey, 'InstallLocation', Value) or
     (CompareText(RemoveBackslashUnlessRoot(Value), LegacyDir) <> 0) or
     not RegQueryStringValue(HKLM64, LegacyUninstallKey, 'UninstallString', Value) or
     (CompareText(Value, '"' + LegacyUninstaller + '"') <> 0) or
     not IsRegularLegacyPath(ExpandConstant('{commonpf64}')) or
     not IsRegularLegacyPath(LegacyDir) or not IsRegularLegacyPath(LegacyUninstaller) then
    Exit;

  if MsgBox(CustomMessage('LegacyConfirm'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) <> IDYES then
    Exit;

  if not Exec(LegacyUninstaller, '/SILENT /NORESTART', LegacyDir, SW_SHOWNORMAL,
      ewWaitUntilTerminated, ResultCode) or (ResultCode <> 0) or
      RegKeyExists(HKLM64, LegacyUninstallKey) then
  begin
    Result := CustomMessage('LegacyRemovalFailed');
    Exit;
  end;

  Result := '';
end;
