; Local setup for the complete, self-contained Release build.
#include "Winhance.ForkIdentity.iss"
[Setup]
AppId={#ForkAppId}
AppName={#ForkProductName}
AppVersion=26.06.12
AppPublisher={#ForkPublisher}
AppPublisherURL={#ForkRepository}
AppSupportURL={#ForkRepository}
AppUpdatesURL={#ForkReleases}
DefaultDirName={commonpf64}\{#ForkDirectory}
UsePreviousAppDir=no
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
UninstallDisplayIcon={app}\Winhance.exe
SetupIconFile=..\src\Winhance.UI\Assets\AppIcons\winhance-rocket.ico
LicenseFile=..\LICENSE.txt
OutputBaseFilename=Instalar_Winhance_Renafcampos27
Compression=lzma2/fast
SolidCompression=yes
CloseApplications=yes
CloseApplicationsFilter=Winhance.exe,winhance_resident.exe
RestartApplications=no
WizardStyle=modern

[Languages]
Name: "portuguese"; MessagesFile: "compiler:Languages\Portuguese.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Files]
Source: "..\src\Winhance.UI\bin\x64\Release\net10.0-windows10.0.19041.0\win-x64\*"; Excludes: "nul,onnxruntime.dll,DirectML.dll,Assets\Sponsors\*,Assets\ModeIcons\winhance-document-build.png"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{commonprograms}\Winhance"; Filename: "{app}\Winhance.exe"; WorkingDir: "{app}"

[Tasks]
Name: "startup"; Description: "{cm:WinhanceStartupTask}"

[UninstallRun]
Filename: "{app}\Winhance.exe"; Parameters: "--remove-startup --exit"; Flags: runhidden waituntilterminated; RunOnceId: "WinhanceResidentCleanup"

#include "Winhance.LegacyMigration.iss"
#include "Winhance.Startup.iss"

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := PrepareForkInstall;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  RegisterStartupIfSelected(CurStep, 'startup');
end;
