param([int]$Pairs=4)
$ErrorActionPreference='Stop'
$dir=Join-Path $PSScriptRoot '../../artifacts/stages1011' | Resolve-Path
$rust=Join-Path $PSScriptRoot '../../src/Winhance.Rust.Power/target/x86_64-pc-windows-msvc/release/examples/interface_study.exe'
$env:CHECK_ICONS='0'
$results=foreach($i in 0..$Pairs){
    $order=if($i%2 -eq 0){'Rust','WinUI'}else{'WinUI','Rust'}
    foreach($kind in $order){
        $env:STUDY_LOG=Join-Path $dir "$kind-$i-$([guid]::NewGuid().ToString('N')).txt"
        $exe=if($kind -eq 'Rust'){$rust}else{Join-Path $dir 'probe/Probe.exe'}
        $p=Start-Process $exe -WorkingDirectory "$dir/probe" -WindowStyle Hidden -PassThru
        try {
            $start=$p.StartTime.ToUniversalTime()
            while(!(Test-Path $env:STUDY_LOG) -and !$p.HasExited -and ([datetime]::UtcNow-$start).TotalSeconds -lt 15){Start-Sleep -Milliseconds 10}
            Start-Sleep -Milliseconds 300
            $p.Refresh()
            $ready=(Get-Item $env:STUDY_LOG).LastWriteTimeUtc
            $text=Get-Content $env:STUDY_LOG -Raw
            if($text -notmatch '^ready (\d+)'){throw $text}
            $row=[pscustomobject]@{series=$i;kind=$kind;ms=[math]::Round(($ready-$start).TotalMilliseconds,1);privateMB=[math]::Round($p.PrivateMemorySize64/1MB,2);workingMB=[math]::Round($p.WorkingSet64/1MB,2);cpuMs=$p.TotalProcessorTime.TotalMilliseconds}
            if($i -eq 0) {
                & "$dir/Accessibility.exe" $Matches[1] | Set-Content "$dir/accessible-$kind.log"
                if ($LASTEXITCODE) {throw "Accessibility check failed for $kind"}
            }
            if(!$p.WaitForExit(7000) -or $p.ExitCode -ne 0){throw "$kind failed"}
            $row
        } finally {if(!$p.HasExited){$p.Kill()}; $p.Dispose()}
    }
}
$results | Export-Csv "$dir/results.csv"
$results | Format-Table





