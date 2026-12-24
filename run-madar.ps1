# Backward-compatible alias: starts Madar via start.ps1
param([switch]$Force, [switch]$Rebuild)
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
& (Join-Path $root 'start.ps1') -Force:$Force -Rebuild:$Rebuild
