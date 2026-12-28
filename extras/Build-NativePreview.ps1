# Rebuild the isolated native preview without touching the installed application.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$out = Join-Path $root 'artifacts/stage27.6'
New-Item -ItemType Directory -Force -Path $out | Out-Null
$rc = Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin\*\x64\rc.exe' | Sort-Object FullName | Select-Object -Last 1
if (!$rc) { throw 'Windows SDK resource compiler missing.' }
$previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location (Join-Path $root 'src/Winhance.Rust.Power')
try {
    $version = (Get-FileHash src/shell/preview.rc).Hash.Substring(0,6) + (Get-FileHash src/shell/winhance.manifest).Hash.Substring(0,6)
    $icon = (Get-FileHash src/shell/winhance.ico).Hash.Substring(0,12)
    $resource = Join-Path $out "preview-$version-$icon.res"
    & $rc.FullName /nologo /fo $resource src/shell/preview.rc
    if ($LASTEXITCODE) { throw 'Icon compilation failed.' }
    $target = 'x86_64-pc-windows-msvc'
    # Keep workstation changes and global keyboard tests out of package builds.
    $excluded = @(
        'keys::tests::a_built_in_screen_accepts_its_own_brightness'
        'keys::tests::a_sent_key_arrives_as_a_hotkey'
        'keys::tests::keys_are_taken_only_while_they_are_in_use'
        'runtime::tests::open_app_is_followed_paused_and_released_without_changing_the_plan'
        'tasks::tests::a_task_is_turned_off_and_on'
        'display::tests::windows_accepts_the_current_rate_of_every_screen'
    )
    $filters = foreach ($case in $excluded) { '--skip'; $case }
    cargo test --features shell --locked --target $target -- --test-threads=1 @filters
    if ($LASTEXITCODE) { throw 'Rust tests failed.' }
    # Published files must not carry the folder names of this PC.
    # Encoded flags override .cargo/config.toml, so carry its static runtime flag too.
    $env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~$([char]31)-Ctarget-feature=+crt-static"
    cargo rustc --features shell --bin winhance_shell --release --locked --target $target -- -C "link-arg=$resource"
    if ($LASTEXITCODE) { throw 'Release compilation failed.' }
    $file = Join-Path $out 'Winhance_Rust_Fase27.6.exe'
    Copy-Item -LiteralPath "target/$target/release/winhance_shell.exe" -Destination $file -Force
    Get-FileHash -LiteralPath $file
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags
    Pop-Location
}

