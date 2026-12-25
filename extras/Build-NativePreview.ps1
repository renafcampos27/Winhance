# Rebuild the isolated native preview without touching the installed application.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$out = Join-Path $root 'artifacts/stage23.2'
New-Item -ItemType Directory -Force -Path $out | Out-Null
$rc = Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin\*\x64\rc.exe' | Sort-Object FullName | Select-Object -Last 1
if (!$rc) { throw 'Windows SDK resource compiler missing.' }
Push-Location (Join-Path $root 'src/Winhance.Rust.Power')
try {
    $version = (Get-FileHash src/shell/preview.rc).Hash.Substring(0,6) + (Get-FileHash src/shell/winhance.manifest).Hash.Substring(0,6)
    $icon = (Get-FileHash ../Winhance.UI/Assets/AppIcons/winhance-rocket.ico).Hash.Substring(0,12)
    $resource = Join-Path $out "preview-$version-$icon.res"
    & $rc.FullName /nologo /fo $resource src/shell/preview.rc
    if ($LASTEXITCODE) { throw 'Icon compilation failed.' }
    $target = 'x86_64-pc-windows-msvc'
    cargo test --features shell --locked --target $target
    if ($LASTEXITCODE) { throw 'Rust tests failed.' }
    # Published files must not carry the folder names of this PC.
    $env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~"
    cargo rustc --features shell --bin winhance_shell --release --locked --target $target -- -C "link-arg=$resource"
    if ($LASTEXITCODE) { throw 'Release compilation failed.' }
    $file = Join-Path $out 'Winhance_Rust_Fase23.2.exe'
    Copy-Item -LiteralPath "target/$target/release/winhance_shell.exe" -Destination $file -Force
    Get-FileHash -LiteralPath $file
} finally {
    Remove-Item Env:CARGO_ENCODED_RUSTFLAGS -ErrorAction SilentlyContinue
    Pop-Location
}

