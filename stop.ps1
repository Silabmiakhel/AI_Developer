# Stop Madar: Django, Rust model core, and the llama-server child
# Usage: .\stop.ps1

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$runDir = Join-Path $root '.run'

$settingsPath = Join-Path $root 'model_core\settings.json'
$settings = if (Test-Path $settingsPath) { Get-Content -LiteralPath $settingsPath -Raw | ConvertFrom-Json } else { $null }
$corePort  = [int]$(if ($settings -and $settings.core_port)  { $settings.core_port }  else { 8095 })
$llamaPort = [int]$(if ($settings -and $settings.llama_port) { $settings.llama_port } else { 8093 })
$embedPort = $llamaPort + 1
$webPort = 8000
$ports = @($webPort, $corePort, $llamaPort, $embedPort)

$allProcs = @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue)
$targets = New-Object 'System.Collections.Generic.HashSet[int]'

# 1) PIDs recorded by start.ps1
if (Test-Path $runDir) {
  Get-ChildItem -LiteralPath $runDir -Filter '*.pid' -ErrorAction SilentlyContinue | ForEach-Object {
    $v = 0
    if ([int]::TryParse((Get-Content -LiteralPath $_.FullName -Raw).Trim(), [ref]$v)) { [void]$targets.Add($v) }
  }
}

# 2) Processes listening on Madar's ports
Get-NetTCPConnection -State Listen -ErrorAction SilentlyContinue |
  Where-Object { $ports -contains $_.LocalPort } |
  ForEach-Object { [void]$targets.Add([int]$_.OwningProcess) }

# 3) Madar's own Django / llama-server even if not listening right now
foreach ($p in $allProcs) {
  $exe = [string]$p.ExecutablePath
  $cmd = [string]$p.CommandLine
  if ($exe -and $exe.StartsWith($root, [System.StringComparison]::OrdinalIgnoreCase) -and $cmd -like '*manage.py*runserver*') {
    [void]$targets.Add([int]$p.ProcessId)
  }
  if ($p.Name -eq 'llama-server.exe' -and $cmd -and ($cmd -like "*--port $llamaPort*" -or $cmd -like "*--port $embedPort*")) {
    [void]$targets.Add([int]$p.ProcessId)
  }
}

# 4) Include child processes (e.g. llama-server started by Rust core)
$children = @{}
foreach ($p in $allProcs) {
  $ppid = [int]$p.ParentProcessId
  if (-not $children.ContainsKey($ppid)) { $children[$ppid] = [System.Collections.Generic.List[int]]::new() }
  $children[$ppid].Add([int]$p.ProcessId)
}
$queue = New-Object 'System.Collections.Generic.Queue[int]'
foreach ($id in $targets) { $queue.Enqueue($id) }
while ($queue.Count -gt 0) {
  $cur = $queue.Dequeue()
  if ($children.ContainsKey($cur)) {
    foreach ($child in $children[$cur]) {
      if ($targets.Add($child)) { $queue.Enqueue($child) }
    }
  }
}

$stopped = @()
foreach ($id in $targets) {
  if ($id -le 0) { continue }
  $proc = Get-Process -Id $id -ErrorAction SilentlyContinue
  if ($proc) {
    $label = "$($proc.ProcessName) ($id)"
    Stop-Process -Id $id -Force -ErrorAction SilentlyContinue
    $stopped += $label
  }
}

Start-Sleep -Milliseconds 800

# Clean stale pid files
if (Test-Path $runDir) {
  Get-ChildItem -LiteralPath $runDir -Filter '*.pid' -ErrorAction SilentlyContinue | Remove-Item -Force -ErrorAction SilentlyContinue
}

if ($stopped.Count) {
  Write-Host ('Stopped: ' + ($stopped -join ', '))
} else {
  Write-Host 'No Madar processes were running.'
}

$still = Get-NetTCPConnection -State Listen -ErrorAction SilentlyContinue | Where-Object { $ports -contains $_.LocalPort }
if ($still) {
  $used = ($still | ForEach-Object { $_.LocalPort } | Select-Object -Unique) -join ', '
  Write-Host "Warning: ports still in use: $used"
} else {
  Write-Host 'Madar stopped cleanly.'
}
