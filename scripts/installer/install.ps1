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
# Your sessions, settings and models are in %LOCALAPPDATA%\PHOBIC. Neither installing nor removing touches them.
# Before it was called PHOBIC, it was installed as `agent` or `Local Coding Agent`: such an installation is replaced, its
# data is used where it is, and the command `agent` goes on working.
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
    if ($Hive -eq 'HKCU:') { [Environment]::SetEnvironmentVariable('PHOBIC_INSTALL', $null, 'User') }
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
    $named = Join-Path $To 'phobic.home'
    if (Test-Path $named) { return (Get-Content $named -Raw).Trim() }
    $new, $old = 'PHOBIC', 'LocalCodingAgent' | ForEach-Object { Join-Path $env:LOCALAPPDATA $_ }
    $holds = { param($d) (Test-Path "$d\settings.json") -or (Test-Path "$d\history.db") }
    if (-not (& $holds $new) -and (& $holds $old)) { return $old }
    return $new
}
function Get-Other {
    $id = if ($it.id -eq 'phobic-cli') { 'phobic-desktop' } else { 'phobic-cli' }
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
        $how = if ($it.id -eq 'phobic-cli') { 'phobic sandbox remove' } else { 'Protection > Remove the sandbox, in the app' }
        Say "To remove those as well, stop here and do this first: $how"
        if (-not (Ask 'Go on and leave them?')) { Say 'Nothing was removed.'; return }
    }
    if ($it.path) { Save-Path (Get-OtherPaths) }
    if ($link -and (Test-Path $link)) { Remove-Item $link }
    Remove-Item "$apps\$($it.id)" -Recurse -ErrorAction SilentlyContinue
    # only what was installed: a folder you chose yourself may hold other things
    foreach ($f in @($it.files) + 'phobic.home', 'agent.cmd', "$($it.exe).old", 'setup.json', 'install.ps1') { Remove-Item (Join-Path $To $f) -Recurse -Force -ErrorAction SilentlyContinue }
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
# ------------------------------------------------------------------ from before the name
# returns where an older installation is, or nothing
function Get-Former {
    $place = (Get-ItemProperty "$apps\$($it.was.id)" -ErrorAction SilentlyContinue).InstallLocation
    foreach ($d in $place, (Join-Path $env:LOCALAPPDATA "Programs\$($it.was.folder)")) {
        if ($d -and $d.TrimEnd('\') -ne $To -and (Test-Path (Join-Path $d $it.was.exe))) { return $d.TrimEnd('\') }
    }
}
$former = if ($it.was) { Get-Former }
if ($former) {
    $named = Join-Path $former 'agent.home'
    if ((Test-Path $named) -and -not (Test-Path (Join-Path $To 'phobic.home'))) { Copy-Item $named (Join-Path $To 'phobic.home') }
    if ($it.path) { Set-Content (Join-Path $To 'agent.cmd') "@`"%~dp0$($it.exe)`" %*" -Encoding ascii }
    $open = @(Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith("$former\", 'OrdinalIgnoreCase') })
    if ($open) { Say "The old version in $former is still open. Close it and install once more to remove it." Yellow }
    else {
        $list = try { (Get-Content (Join-Path $former 'setup.json') -Raw -ErrorAction Stop | ConvertFrom-Json).files } catch { 'tools', 'profiles', 'packages', 'abl.cmd', 'MANUAL.md', 'LICENCES.txt' }
        foreach ($f in @($list) + $it.was.exe, "$($it.was.exe).old", 'agent.home', 'setup.json', 'install.ps1') { Remove-Item (Join-Path $former $f) -Recurse -Force -ErrorAction SilentlyContinue }
        if ((Test-Path $former) -and -not (Get-ChildItem $former -Force)) { Remove-Item $former }
        Remove-Item "$apps\$($it.was.id)" -Recurse -ErrorAction SilentlyContinue
        if ($it.was.shortcut) { Remove-Item (Join-Path $env:APPDATA "Microsoft\Windows\Start Menu\Programs\$($it.was.shortcut).lnk") -ErrorAction SilentlyContinue }
        Say 'It replaces the version from before it was called PHOBIC. Your sessions, settings and models are the same.'
    }
}
if ($it.path) { Save-Path (@(Get-OtherPaths | Where-Object { -not $former -or $_.TrimEnd('\') -ne $former }) + $To) }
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
