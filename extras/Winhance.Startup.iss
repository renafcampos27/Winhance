[CustomMessages]
portuguese.WinhanceStartupTask=Iniciar o Winhance ao entrar no Windows
english.WinhanceStartupTask=Start Winhance when I sign in to Windows
portuguese.WinhanceStartupAccount=O Winhance foi instalado. Para configurar o arranque automático, entra no Windows na conta de administrador que o vai utilizar e executa o instalador nessa conta.
english.WinhanceStartupAccount=Winhance was installed. To configure automatic startup, sign in to Windows with the administrator account that will use Winhance and run setup in that account.
portuguese.WinhanceStartupFailed=O Winhance foi instalado, mas não foi possível registá-lo nas Aplicações de arranque (código %1). Abre o Winhance e verifica a opção de arranque nas Definições.
english.WinhanceStartupFailed=Winhance was installed, but it could not be registered in Startup apps (code %1). Open Winhance and check its startup option in Settings.

[Code]
procedure RegisterStartupIfSelected(CurStep: TSetupStep; const TaskName: String);
var
  ResultCode: Integer;
  Started: Boolean;
  StartupError: String;
begin
  if (CurStep <> ssPostInstall) or (not WizardIsTaskSelected(TaskName)) then
    Exit;

  Started := Exec(ExpandConstant('{app}\Winhance.exe'), '--register-startup',
    ExpandConstant('{app}'), SW_HIDE, ewWaitUntilTerminated, ResultCode);
  if Started and (ResultCode = 0) then
  begin
    Log('Winhance startup task and shortcut registered.');
    Exit;
  end;

  if Started and (ResultCode = 2) then
    StartupError := ExpandConstant('{cm:WinhanceStartupAccount}')
  else
    StartupError := FmtMessage(CustomMessage('WinhanceStartupFailed'), [IntToStr(ResultCode)]);
  Log(StartupError);
  SuppressibleMsgBox(StartupError, mbError, MB_OK, IDOK);
end;
