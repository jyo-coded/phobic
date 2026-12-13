# Installs, updates or removes one program: the command line or the desktop app, whichever this folder holds. Each works
# without the other. Installed side by side they use the same sessions, settings and models.
#
#   Install.cmd                 installs or updates (double-click it)
#   .\install.ps1 -Remove       removes it again; Windows' own list of apps does the same
#
# No admin rights: everything goes into your own user account. What it puts there:
#   - the program, in %LOCALAPPDATA%\Programs
#   - the command line: its folder on your PATH.  The desktop app: an entry in the start menu
#   - an entry in Windows' list of installed apps
# Your sessions, settings and models are in %LOCALAPPDATA%\LocalCodingAgent. Neither installing nor removing touches them.
param(
    [string]$To = '',
    [switch]$Remove,
    # answers every question with yes
    [switch]$Yes,
    # for the tests: another place than your own part of the registry
    [string]$Hive = 'HKCU:'
)
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot
$it = Get-Content (Join-Path $here 'setup.json') -Raw | ConvertFrom-Json
if (-not $To) { $To = if ($Remove) { $here } else { Join-Path $env:LOCALAPPDATA "Programs\$($it.folder)" } }
$To = [IO.Path]::GetFullPath($To).TrimEnd('\')
$apps = "$Hive\Software\Microsoft\Windows\CurrentVersion\Uninstall"
$link = if ($it.shortcut) { Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\$($it.shortcut).lnk" }

function Say($text, $colour = 'Gray') { Write-Host "  $text" -ForegroundColor $colour }
function Ask($text) {
    if ($Yes) { return $true }
    return (Read-Host "  $text [y/N]") -match '^\s*(y|yes)\s*$'
}
function Save-Path($list) {
    New-Item "$Hive\Environment" -Force:$false -ErrorAction SilentlyContinue | Out-Null
    Set-ItemProperty "$Hive\Environment" Path ($list -join ';') -Type ExpandString
    # open programs are told that something changed
    if ($Hive -eq 'HKCU:') { [Environment]::SetEnvironmentVariable('AGENT_INSTALL', $null, 'User') }
}
# read as it is stored: parts such as %USERPROFILE% in it stay what they are
function Get-OtherPaths {
    $key = Get-Item "$Hive\Environment" -ErrorAction SilentlyContinue
    if (-not $key) { return @() }
    return @([string]$key.GetValue('Path', '', 'DoNotExpandEnvironmentNames') -split ';' | Where-Object { $_ -and $_.TrimEnd('\') -ne $To })
}
function Get-Running { @(Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith("$To\", 'OrdinalIgnoreCase') }) }
# the folder with your data: named in a file beside the command line, or the usual one
function Get-Data {
    $named = Join-Path $To 'agent.home'
    if (Test-Path $named) { return (Get-Content $named -Raw).Trim() }
    return Join-Path $env:LOCALAPPDATA 'LocalCodingAgent'
}
function Get-Other {
    $id = if ($it.id -eq 'agent-cli') { 'agent-desktop' } else { 'agent-cli' }
    return Get-ItemProperty "$apps\$id" -ErrorAction SilentlyContinue
}

Write-Host ''
Write-Host "  $($it.title) $($it.version)" -ForegroundColor White

# ------------------------------------------------------------------ removing
if ($Remove) {
    if (-not (Test-Path (Join-Path $To $it.exe))) { throw "It is not installed in $To." }
    if (Get-Running) { throw "It is running. Close it first, then try again." }
    $data = Get-Data
    if ((Test-Path (Join-Path $data 'sandbox\config.json')) -and -not (Get-Other)) {
        Say 'Its sandbox is still set up: two hidden Windows accounts and their firewall rules.' Yellow
        $how = if ($it.id -eq 'agent-cli') { 'agent sandbox remove' } else { 'Protection > Remove the sandbox, in the app' }
        Say "To remove those as well, stop here and do this first: $how"
        if (-not (Ask 'Go on and leave them?')) { Say 'Nothing was removed.'; return }
    }
    if ($it.path) { Save-Path (Get-OtherPaths) }
    if ($link -and (Test-Path $link)) { Remove-Item $link }
    Remove-Item "$apps\$($it.id)" -Recurse -ErrorAction SilentlyContinue
    # only what was installed: a folder you chose yourself may hold other things
    foreach ($f in @($it.files) + 'agent.home', "$($it.exe).old", 'setup.json', 'install.ps1') { Remove-Item (Join-Path $To $f) -Recurse -Force -ErrorAction SilentlyContinue }
    if ((Test-Path $To) -and -not (Get-ChildItem $To -Force)) { Remove-Item $To }
    Say 'Removed.' Green
    if (Get-Other) { Say 'The other program stays as it is.' }
    if (Test-Path $data) { Say "Your sessions, settings and models are still in $data" }
    return
}

# ------------------------------------------------------------------ can it run here?
if (-not [Environment]::Is64BitOperatingSystem -or [Environment]::OSVersion.Version.Build -lt 17763) { throw 'It needs 64-bit Windows 10 (version 1809) or newer.' }
function Add-FromMicrosoft($what, $id, $why, $page) {
    Say "$what is missing on this computer. $why" Yellow
    if ((Get-Command winget -ErrorAction SilentlyContinue) -and (Ask "Install it from Microsoft now (winget install $id)?")) {
        winget install --id $id --exact --accept-source-agreements --accept-package-agreements
        if ($LASTEXITCODE -eq 0) { return }
    }
    Say "You can get it here: $page"
}
$system = Join-Path $env:SystemRoot 'System32'
if (@('msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll' | Where-Object { -not (Test-Path (Join-Path $system $_)) })) {
    Add-FromMicrosoft 'The Visual C++ runtime' 'Microsoft.VCRedist.2015+.x64' 'The model engine needs it.' 'https://aka.ms/vs/17/release/vc_redist.x64.exe'
}
if ($it.webview) {
    $id = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
    $found = "HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$id", "HKCU:\Software\Microsoft\EdgeUpdate\Clients\$id" | ForEach-Object { (Get-ItemProperty $_ -ErrorAction SilentlyContinue).pv } | Where-Object { $_ -and $_ -ne '0.0.0.0' }
    if (-not $found) { Add-FromMicrosoft 'WebView2' 'Microsoft.EdgeWebView2Runtime' 'The window is drawn with it.' 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' }
}

# ------------------------------------------------------------------ installing
foreach ($f in $it.files) { if (-not (Test-Path (Join-Path $here $f))) { throw "This package is not complete: $f is missing." } }
$update = Test-Path (Join-Path $To $it.exe)
New-Item -ItemType Directory -Force $To | Out-Null
if ($here.TrimEnd('\') -ne $To) {
    $exe = Join-Path $To $it.exe
    # a running program can't be replaced, but moved aside: it goes on as it is until it is closed
    if (Test-Path $exe) {
        Get-ChildItem $To -Filter "$($it.exe)*.old" | Remove-Item -Force -ErrorAction SilentlyContinue
        $aside = "$exe.old"
        if (Test-Path $aside) { $aside = "$exe.$([DateTime]::Now.Ticks).old" }
        Move-Item $exe $aside
    }
    foreach ($f in @($it.files) + 'setup.json', 'install.ps1') { Copy-Item (Join-Path $here $f) $To -Recurse -Force }
    # files from a downloaded archive are marked, and Windows would ask about every one of them
    Get-ChildItem $To -Recurse -File | Unblock-File -ErrorAction SilentlyContinue
    Get-ChildItem $To -Filter "$($it.exe)*.old" | Remove-Item -Force -ErrorAction SilentlyContinue
}
if ($it.path) { Save-Path (@(Get-OtherPaths) + $To) }
if ($link) {
    New-Item -ItemType Directory -Force (Split-Path $link) | Out-Null
    $s = (New-Object -ComObject WScript.Shell).CreateShortcut($link)
    $s.TargetPath = Join-Path $To $it.exe
    $s.WorkingDirectory = $To
    $s.Description = $it.title
    $s.Save()
}
New-Item "$apps\$($it.id)" -Force | Out-Null
$size = [int]((Get-ChildItem $To -Recurse -File | Measure-Object Length -Sum).Sum / 1KB)
$entry = [ordered]@{
    DisplayName = $it.title; DisplayVersion = $it.version; InstallLocation = $To; DisplayIcon = (Join-Path $To $it.exe); EstimatedSize = $size; NoModify = 1; NoRepair = 1
    UninstallString = "powershell.exe -NoProfile -ExecutionPolicy Bypass -File `"$To\install.ps1`" -Remove"
}
foreach ($k in $entry.Keys) { Set-ItemProperty "$apps\$($it.id)" $k $entry[$k] -Type $(if ($entry[$k] -is [int]) { 'DWord' } else { 'String' }) }

Say "$(if ($update) { 'Updated' } else { 'Installed' }) in $To" Green
if (Get-Running) { Say 'It is still open: the new version is used after the next start.' Yellow }
if (Get-Other) { Say 'It uses the same sessions, settings and models as the other program on this computer.' }
Say $it.next White
