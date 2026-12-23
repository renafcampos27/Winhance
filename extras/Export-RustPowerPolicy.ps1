# Run in PowerShell 7 after building Winhance.Core.
param(
    [Parameter(Mandatory = $true)][string]$CoreAssembly
)

$ErrorActionPreference = 'Stop'
$null = [Reflection.Assembly]::LoadFrom((Resolve-Path -LiteralPath $CoreAssembly).Path)

function Convert-NativeBound([long]$value, [string]$units) {
    switch ($units) {
        'minutes' { return $value * 60 }
        'hours' { return $value * 3600 }
        default { return $value }
    }
}

$entries = @(
    foreach ($setting in [Winhance.Core.Features.Optimize.Models.PowerOptimizations]::GetPowerOptimizations().Settings) {
        foreach ($power in $setting.PowerCfgSettings) {
            $range = $setting.NumericRange
            [ordered]@{
                id = $setting.Id
                subgroup = ([guid]$power.SubgroupGuid).ToString()
                setting = ([guid]$power.SettingGuid).ToString()
                ac = $power.PowerModeSupport -ne 'DCOnly'
                dc = $power.PowerModeSupport -ne 'ACOnly'
                min = if ($null -ne $range) { Convert-NativeBound $range.MinValue $range.Units } else { 0 }
                max = if ($null -ne $range) { Convert-NativeBound $range.MaxValue $range.Units } else { [uint32]::MaxValue }
            }
        }
    }
)
$target = Join-Path $PSScriptRoot '..\src\Winhance.Rust.Power\src\resident\power-policy.json'
$text = ConvertTo-Json -InputObject ($entries | Sort-Object { $_.id }, { $_.subgroup }, { $_.setting }) -Depth 3
[IO.File]::WriteAllText($target, $text + [Environment]::NewLine, [Text.UTF8Encoding]::new($false))
