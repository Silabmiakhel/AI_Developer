param([ValidateRange(1,3600)][int]$TimeoutSeconds = 120)
$ErrorActionPreference = "Stop"
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    cargo build --release --target x86_64-pc-windows-gnu --bin bench_graph_compare
    if ($LASTEXITCODE -ne 0) { throw "Benchmark build failed" }
    $exe = (Resolve-Path ".\target\x86_64-pc-windows-gnu\release\bench_graph_compare.exe").Path
    foreach ($shape in @("tree","chain","layered")) {
        foreach ($size in @(1000,10000,100000)) {
            foreach ($engine in @("numeric","string")) {
                Write-Host "RUN $engine $shape $size"
                $out = [System.IO.Path]::GetTempFileName()
                $err = [System.IO.Path]::GetTempFileName()
                $p = $null
                try {
                    $p = Start-Process -FilePath $exe -ArgumentList @($engine,$shape,"$size") -RedirectStandardOutput $out -RedirectStandardError $err -PassThru -NoNewWindow
                    # Retain the process handle before exit (Windows PowerShell 5.1).
                    $null = $p.Handle
                    if (-not $p.WaitForExit($TimeoutSeconds * 1000)) {
                        if (-not $p.HasExited) { $p.Kill() }
                        $p.WaitForExit()
                        Write-Host "TIMEOUT,$engine,$shape,$size,$TimeoutSeconds"
                    } else {
                        $p.WaitForExit()
                        $code = $p.ExitCode
                        if ($null -eq $code) {
                            Write-Host "STATUS_UNKNOWN,$engine,$shape,$size"
                            Get-Content $out
                            Get-Content $err
                        } elseif ($code -eq 0) { Get-Content $out }
                        else {
                            Write-Host "FAILED,$engine,$shape,$size,$code"
                            Get-Content $out
                            Get-Content $err
                        }
                    }
                } finally {
                    if ($null -ne $p) {
                        if (-not $p.HasExited) { $p.Kill(); $p.WaitForExit() }
                        $p.Dispose()
                    }
                    Remove-Item -LiteralPath $out,$err -ErrorAction SilentlyContinue
                }
            }
        }
    }
} finally { Pop-Location }
