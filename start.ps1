# Start Madar: Rust model core + Django web UI
# Usage:
#   .\start.ps1            # start what is not already running
#   .\start.ps1 -Force     # stop existing Madar processes first, then start fresh
#   .\start.ps1 -Rebuild   # rebuild Rust core before starting

param(
  [switch]$Force,
  [switch]$Rebuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$env:Path = "$root\model_core\native\openblas\bin;" + $env:Path
$runDir = Join-Path $root '.run'
New-Item -ItemType Directory -Force -Path $runDir | Out-Null

$settingsPath = Join-Path $root 'model_core\settings.json'
$settings = if (Test-Path $settingsPath) { Get-Content -LiteralPath $settingsPath -Raw | ConvertFrom-Json } else { $null }
$coreHost = if ($settings -and $settings.core_host) { $settings.core_host } else { '127.0.0.1' }
$corePort = [int]$(if ($settings -and $settings.core_port) { $settings.core_port } else { 8095 })
$webHost = '127.0.0.1'
$webPort = 8000

# MySQL password is supplied via environment (never stored in source or docs).
# An optional untracked .env.local file may provide MADAR_DB_PASSWORD=... for convenience.
if (-not $env:MADAR_DB_PASSWORD) {
  $envFile = Join-Path $root '.env.local'
  if (Test-Path $envFile) {
    $line = Get-Content -LiteralPath $envFile | Where-Object { $_ -match '^\s*MADAR_DB_PASSWORD\s*=' } | Select-Object -First 1
    if ($line) {
      $env:MADAR_DB_PASSWORD = ($line -replace '^\s*MADAR_DB_PASSWORD\s*=\s*', '').Trim().Trim('"', "'")
    }
  }
}
if (-not $env:MADAR_DB_PASSWORD) {
  throw 'Set MADAR_DB_PASSWORD environment variable (or untracked .env.local) before starting Madar.'
}

$coreUrl = "http://${coreHost}:${corePort}"
$webUrl  = "http://${webHost}:${webPort}"

function Test-Listening([int]$port) {
  return [bool](Get-NetTCPConnection -LocalPort $port -State Listen -ErrorAction SilentlyContinue)
}

function Wait-Url([string]$url, [int]$timeoutSec = 30) {
  $deadline = (Get-Date).AddSeconds($timeoutSec)
  while ((Get-Date) -lt $deadline) {
    try {
      $resp = Invoke-WebRequest -Uri $url -UseBasicParsing -TimeoutSec 2
      return $resp
    } catch { Start-Sleep -Milliseconds 500 }
  }
  return $null
}

if ($Force) {
  Write-Host 'Stopping existing Madar processes...'
  & (Join-Path $root 'stop.ps1')
}

# --- Rust model core ---
$coreExe = Join-Path $root 'model_core\target\x86_64-pc-windows-gnu\release\madar-model-core.exe'
if (-not (Test-Path $coreExe)) {
  $coreExe = Join-Path $root 'model_core\target\release\madar-model-core.exe'
}
if ($Rebuild -or -not (Test-Path $coreExe)) {
  Write-Host 'Building Rust model core...'
  $env:Path = "C:\Users\HT\.cargo\bin;C:\msys64\mingw64\bin;$root\model_core\.tools\cmake\cmake-3.30.5-windows-x86_64\bin;" + $env:Path
  Push-Location (Join-Path $root 'model_core')
  try {
    & cargo build --release --target x86_64-pc-windows-gnu
    if ($LASTEXITCODE -ne 0) { throw 'Rust core build failed' }
  } finally { Pop-Location }
  $coreExe = Join-Path $root 'model_core\target\x86_64-pc-windows-gnu\release\madar-model-core.exe'
}

if (-not (Test-Listening $corePort)) {
  $core = Start-Process -FilePath $coreExe -WorkingDirectory $root -PassThru -WindowStyle Hidden `
    -RedirectStandardOutput (Join-Path $runDir 'core.log') `
    -RedirectStandardError  (Join-Path $runDir 'core.err.log')
  Set-Content -LiteralPath (Join-Path $runDir 'core.pid') -Value $core.Id -Encoding ASCII
  Write-Host "Rust model core started (PID $($core.Id))..."
  $null = Wait-Url "$coreUrl/health" 30
} else {
  Write-Host "Rust model core already listening on $coreUrl"
}

try {
  $health = (Invoke-WebRequest -Uri "$coreUrl/health" -UseBasicParsing -TimeoutSec 3).Content
  Write-Host "Core health: $health"
} catch {
  Write-Host "Warning: core health check failed: $($_.Exception.Message)"
  Write-Host "See $runDir\core.err.log"
}

# --- Django web UI ---
if (-not (Test-Listening $webPort)) {
  $py = Join-Path $root 'venv\Scripts\python.exe'
  $django = Start-Process -FilePath $py `
    -ArgumentList @('manage.py', 'runserver', "${webHost}:${webPort}", '--noreload') `
    -WorkingDirectory $root -PassThru -WindowStyle Hidden `
    -RedirectStandardOutput (Join-Path $runDir 'django.log') `
    -RedirectStandardError  (Join-Path $runDir 'django.err.log')
  Set-Content -LiteralPath (Join-Path $runDir 'django.pid') -Value $django.Id -Encoding ASCII
  Write-Host "Django started (PID $($django.Id))..."
  $null = Wait-Url "$webUrl/?page=messages" 20
} else {
  Write-Host "Django already listening on $webUrl"
}

Write-Host ''
Write-Host 'Madar is ready:'
Write-Host "  Messages   : $webUrl/?page=messages"
Write-Host "  Model Panel: $webUrl/?page=model-panel"
Write-Host "  Rust core  : $coreUrl/health"
Write-Host "  Stop with  : .\stop.ps1"
