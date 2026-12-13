# Builds the command line and puts it into a folder of its own, ready to use or to install.
#
#   .\scripts\make-cli.ps1                     into dist\, with the data of the desktop app if it is beside this copy
#   .\scripts\make-cli.ps1 -Data <folder>      with the data (settings, models, sessions) in that folder
#   .\scripts\make-cli.ps1 -OwnData            with data of its own in the usual place
param([string]$Data = '', [switch]$OwnData, [switch]$NoBuild)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dist = Join-Path $root 'dist'
if (-not $NoBuild) {
    Push-Location $root
    cargo build --release -p agent-cli -p agent-sandbox
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
    Pop-Location
}
New-Item -ItemType Directory -Force $dist, "$dist\profiles", "$dist\tools" | Out-Null
$to = "$dist\agent.exe"
Remove-Item "$to.old" -ErrorAction SilentlyContinue
# A running program can't be replaced, but moved aside: it goes on as it is until it is closed
try { Copy-Item "$root\target\release\agent.exe" $to -Force } catch { Move-Item $to "$to.old" -Force; Copy-Item "$root\target\release\agent.exe" $to; Write-Host 'agent.exe is running: the new one is used after the next start' }
Copy-Item "$root\target\release\agent-sandbox.exe" "$dist\tools\" -Force
Copy-Item "$root\assets\profiles\*" "$dist\profiles\" -Force
# the short command
Set-Content "$dist\abl.cmd" '@"%~dp0agent.exe" abl %*' -Encoding ascii

# the first copy of this repository: the desktop app and its data are there
$main = (git -C $root worktree list --porcelain | Select-String '^worktree (.+)$' | Select-Object -First 1).Matches.Groups[1].Value
foreach ($from in "$main\dist\tools\capture.exe", "$main\.dev\build\capture.exe", "$root\.dev\build\capture.exe") {
    if (Test-Path $from) { Copy-Item $from "$dist\tools\" -Force; break }
}
if (-not (Test-Path "$dist\tools\capture.exe")) { Write-Warning 'tools\capture.exe is missing: abl needs it. It is built by spikes\toggle\capture\build.py' }
if (-not $Data -and -not $OwnData -and (Test-Path "$main\dist\home\settings.json")) { $Data = (Resolve-Path "$main\dist\home").Path }
if ($Data) { Set-Content "$dist\agent.home" $Data -Encoding utf8 } else { Remove-Item "$dist\agent.home" -ErrorAction SilentlyContinue }
Write-Host "Ready: $to"
Write-Host $(if ($Data) { "It shares the data in $Data" } else { 'It keeps its data in the usual place' })
