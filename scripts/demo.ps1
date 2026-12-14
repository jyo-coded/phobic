# Opens the desktop app on a fresh copy of the demo project (a small Python module whose tests fail) and,
# with -Run, gives the agent the task straight away.
#
#   .\scripts\demo.ps1          open the app on a fresh demo copy
#   .\scripts\demo.ps1 -Run     ...and start the "fix the failing tests" task
param([switch]$Run)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$src = Join-Path $root 'demo\textstats'
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$dst = Join-Path $root ".dev\demo\try-$stamp"
New-Item -ItemType Directory -Force (Split-Path $dst) | Out-Null
Copy-Item $src $dst -Recurse
$app = Join-Path $root 'dist\phobic-desktop.exe'
$args = @('--project', "`"$dst`"")
if ($Run) { $args += @('--task', '"The tests in test_textstats.py fail. Fix textstats.py so all tests pass. Run them with: python -m unittest -v"') }
Start-Process -FilePath $app -WorkingDirectory (Split-Path $app) -ArgumentList $args
Write-Host "Opened $dst"
