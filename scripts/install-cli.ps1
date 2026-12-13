# Makes `agent` and `abl` work in every terminal: copies the program and puts its folder on your own PATH.
# No admin rights. Nothing outside of the folder and your PATH is touched.
#
#   .\scripts\install-cli.ps1                  installs or updates
#   .\scripts\install-cli.ps1 -Remove          takes both away again; your sessions, settings and models stay
param([string]$To = "$env:LOCALAPPDATA\Programs\agent", [switch]$Remove)
$ErrorActionPreference = 'Stop'
$from = Join-Path (Split-Path -Parent $PSScriptRoot) 'dist'
# read and written as it is stored: parts such as %USERPROFILE% in it stay what they are
$path = [string](Get-Item 'HKCU:\Environment').GetValue('Path', '', 'DoNotExpandEnvironmentNames')
function Save-Path($list) {
    Set-ItemProperty 'HKCU:\Environment' Path ($list -join ';') -Type ExpandString
    [Environment]::SetEnvironmentVariable('AGENT_INSTALL', $null, 'User') # tells open programs that something changed
}
$parts = @($path -split ';' | Where-Object { $_ -and $_.TrimEnd('\') -ne $To.TrimEnd('\') })
if ($Remove) {
    Save-Path $parts
    if (Test-Path "$To\agent.exe") { foreach ($f in 'agent.exe', 'agent.exe.old', 'abl.cmd', 'agent.home', 'tools', 'profiles') { Remove-Item "$To\$f" -Recurse -Force -ErrorAction SilentlyContinue } }
    if ((Test-Path $To) -and -not (Get-ChildItem $To)) { Remove-Item $To }
    Write-Host 'Removed. Your sessions, settings and models are still there.'
    return
}
if (-not (Test-Path "$from\agent.exe")) { throw 'Build it first: .\scripts\make-cli.ps1' }
New-Item -ItemType Directory -Force $To | Out-Null
if (Test-Path "$To\agent.exe") { Remove-Item "$To\agent.exe.old" -ErrorAction SilentlyContinue; Move-Item "$To\agent.exe" "$To\agent.exe.old" -Force }
foreach ($f in 'agent.exe', 'abl.cmd', 'agent.home', 'tools', 'profiles') { if (Test-Path "$from\$f") { Copy-Item "$from\$f" $To -Recurse -Force } }
Remove-Item "$To\agent.exe.old" -ErrorAction SilentlyContinue
Save-Path ($parts + $To)
Write-Host "Installed in $To"
Write-Host 'Open a new terminal, go to any project folder, and type: agent'
