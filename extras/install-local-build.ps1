[CmdletBinding()]
param([switch]$CheckOnly)

$ErrorActionPreference = 'Stop'
$payloadRoot = Join-Path $PSScriptRoot 'App'
$manifestPath = Join-Path $PSScriptRoot 'manifest.json'
$installRoot = Join-Path $env:ProgramFiles 'Winhance-renafcampos27'

function Confirm-Files([string]$root, $manifest) {
    $fullRoot = [IO.Path]::GetFullPath($root).TrimEnd('\') + '\'
    foreach ($entry in $manifest) {
        $filePath = [IO.Path]::GetFullPath((Join-Path $root $entry.Path))
        if (-not $filePath.StartsWith($fullRoot, [StringComparison]::OrdinalIgnoreCase)) {
            throw 'O manifesto contém um caminho fora da pasta da aplicação.'
        }
        if (-not (Test-Path -LiteralPath $filePath -PathType Leaf)) {
            throw "Ficheiro em falta: $($entry.Path)"
        }
        if ((Get-FileHash -LiteralPath $filePath -Algorithm SHA256).Hash -ne $entry.SHA256) {
            throw "O ficheiro não corresponde à versão preparada: $($entry.Path)"
        }
    }
}

try {
    $manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
    if (@($manifest).Count -eq 0) { throw 'O manifesto de atualização está vazio.' }
    Confirm-Files $payloadRoot $manifest
    if (-not (Test-Path -LiteralPath (Join-Path $installRoot 'Winhance.exe'))) {
        throw "Não encontrei a instalação em $installRoot. Este pacote atualiza uma instalação existente."
    }
    if ($CheckOnly) {
        Write-Output "Pacote verificado: $($manifest.Count) ficheiros. Destino: $installRoot"
        exit 0
    }

    $principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
    if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
        $child = Start-Process -FilePath 'powershell.exe' -ArgumentList @('-NoProfile', '-File', ('"' + $PSCommandPath + '"')) -Verb RunAs -Wait -PassThru
        exit $child.ExitCode
    }

    Write-Host 'Fecha o Winhance pelo menu Sair antes de continuar.'
    $null = Read-Host 'Quando estiver fechado, carrega em Enter'
    if (Get-Process -Name Winhance -ErrorAction SilentlyContinue) {
        throw 'O Winhance continua aberto. Fecha-o pelo menu Sair e volta a executar a atualização.'
    }

    $backupRoot = Join-Path $PSScriptRoot ('Backups\' + (Get-Date -Format 'yyyyMMdd_HHmmss_fff'))
    $backupApp = Join-Path $backupRoot 'App_anterior'
    $backupPlans = Join-Path $backupRoot 'Planos'
    $null = New-Item -ItemType Directory -Path $backupApp, $backupPlans
    Write-Host 'A preservar a versão instalada e os planos de energia...'
    $previousFiles = @(Get-ChildItem -LiteralPath $installRoot -Recurse -File -Force | ForEach-Object {
        [pscustomobject]@{
            Path = $_.FullName.Substring($installRoot.Length + 1)
            SHA256 = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash
        }
    })
    Get-ChildItem -LiteralPath $installRoot -Force | Copy-Item -Destination $backupApp -Recurse -Force
    Confirm-Files $backupApp $previousFiles
    $previousFiles | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $backupRoot 'manifest_anterior.json') -Encoding UTF8
    $preferences = Join-Path $env:LOCALAPPDATA 'Winhance\Config\UserPreferences.json'
    if (Test-Path -LiteralPath $preferences) {
        Copy-Item -LiteralPath $preferences -Destination (Join-Path $backupRoot 'UserPreferences.json')
    }
    $schemeList = (& powercfg.exe /list | Out-String)
    if ($LASTEXITCODE -ne 0) { throw 'Não foi possível listar os planos de energia para salvaguarda.' }
    $schemes = [regex]::Matches($schemeList, '[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}') | ForEach-Object { $_.Value } | Select-Object -Unique
    if (-not $schemes) { throw 'Não foram encontrados planos para salvaguarda.' }
    foreach ($scheme in $schemes) {
        $planFile = Join-Path $backupPlans ($scheme + '.pow')
        & powercfg.exe /export $planFile $scheme
        if ($LASTEXITCODE -ne 0 -or (Get-Item -LiteralPath $planFile).Length -eq 0) {
            throw "Não foi possível exportar o plano $scheme. A aplicação não foi atualizada."
        }
    }

    Write-Host 'A atualizar e a conferir os ficheiros...'
    try {
        Get-ChildItem -LiteralPath $payloadRoot -Force | Copy-Item -Destination $installRoot -Recurse -Force
        Confirm-Files $installRoot $manifest
    }
    catch {
        Get-ChildItem -LiteralPath $backupApp -Force | Copy-Item -Destination $installRoot -Recurse -Force
        throw "Falha na atualização; os ficheiros anteriores foram repostos. $($_.Exception.Message)"
    }
    Write-Host 'Atualização concluída. Abre o Winhance pelo teu atalho habitual.' -ForegroundColor Green
    Write-Host "Cópia da instalação, preferências e planos: $backupRoot"
    $null = Read-Host 'Carrega em Enter para fechar'
}
catch {
    Write-Host $_.Exception.Message -ForegroundColor Red
    if (-not $CheckOnly) { $null = Read-Host 'Carrega em Enter para fechar' }
    exit 1
}
