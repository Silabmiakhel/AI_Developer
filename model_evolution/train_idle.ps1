param(
 [Parameter(Mandatory=$true)][ValidateSet('nightly_experience','weekly_books')][string]$Track,
 [Parameter(Mandatory=$true)][string]$TrainExecutable,
 [Parameter(Mandatory=$true)][string]$ConvertExecutable,
 [Parameter(Mandatory=$true)][string]$EvaluateExecutable,
 [Parameter(Mandatory=$true)][string]$JobDirectory,
 [switch]$AuthorizedIdleJob
)
$ErrorActionPreference='Stop'
if (!$AuthorizedIdleJob) { throw 'Explicit scheduler authorization required' }
if (!(Test-Path -LiteralPath $JobDirectory -PathType Container)) { throw 'Missing job directory' }
$mem = @( & nvidia-smi --query-gpu=memory.used --format=csv,noheader,nounits )
if ($LASTEXITCODE -ne 0 -or $mem.Count -eq 0) { throw 'GPU telemetry unavailable' }
foreach ($line in $mem) { if ($line.Trim() -notmatch '^\d+$' -or [long]$line.Trim() -ge 1000) { throw 'GPU busy' } }
$config=Join-Path $PSScriptRoot "configs/$Track.yaml"
& $TrainExecutable $config $JobDirectory
if ($LASTEXITCODE -ne 0) { throw 'Training failed' }
& $ConvertExecutable $JobDirectory
if ($LASTEXITCODE -ne 0) { throw 'Conversion failed' }
& $EvaluateExecutable $JobDirectory
if ($LASTEXITCODE -ne 0) { throw 'Evaluation failed' }
