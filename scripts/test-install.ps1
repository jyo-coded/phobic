# Installs the packages from release\ the way people would, and looks at what happens: each alone, both together, updates,
# and removing one while the other stays. Everything goes into folders and a part of the registry made for this, which are
# deleted at the end: your own installation, your PATH and your data are not touched.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$zips = Get-ChildItem "$root\release\agent-*.zip"
if ($zips.Count -ne 2) { throw 'Make both packages first: .\scripts\package.ps1' }
$lab = Join-Path ([IO.Path]::GetTempPath()) "agent-install-$PID"
$hive = 'HKCU:\Software\agent-install-test'
$before = [string](Get-Item 'HKCU:\Environment').GetValue('Path', '', 'DoNotExpandEnvironmentNames')
$env:LOCALAPPDATA = "$lab\Local"; $env:APPDATA = "$lab\Roaming"
Remove-Item Env:AGENT_HOME, Env:AGENT_CAPTURE -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $env:LOCALAPPDATA, $env:APPDATA | Out-Null
$cli = "$env:LOCALAPPDATA\Programs\agent"; $app = "$env:LOCALAPPDATA\Programs\agent-desktop"; $data = "$env:LOCALAPPDATA\LocalCodingAgent"
$link = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Local Coding Agent.lnk"
$script:ok = 0; $script:bad = 0
function Check($what, [bool]$holds) { if ($holds) { $script:ok++; Write-Host "  ok    $what" } else { $script:bad++; Write-Host "  FAIL  $what" -ForegroundColor Red } }
function Start-Over {
    foreach ($d in $cli, $app, $data, "$lab\Roaming\Microsoft") { if (Test-Path $d) { Remove-Item $d -Recurse -Force } }
    if (Test-Path $hive) { Remove-Item $hive -Recurse }
    New-Item "$hive\Environment" -Force | Out-Null
    Set-ItemProperty "$hive\Environment" Path '%USERPROFILE%\bin;C:\Tools' -Type ExpandString
}
function Get-TestPath { [string](Get-Item "$hive\Environment").GetValue('Path', '', 'DoNotExpandEnvironmentNames') }
function Test-Entry($id) { Test-Path "$hive\Software\Microsoft\Windows\CurrentVersion\Uninstall\$id" }
# as a process of its own, as with a double click
function Invoke-Setup($dir, [string[]]$with) {
    $ErrorActionPreference = 'Continue' # what it writes as an error is a result here
    $o = & powershell -NoProfile -ExecutionPolicy Bypass -File "$dir\install.ps1" -Yes -Hive $hive @with 2>&1 | Out-String
    return @{ text = $o; code = $LASTEXITCODE }
}
try {
    foreach ($z in $zips) { Expand-Archive $z "$lab\unpacked" }
    $pc = (Get-ChildItem "$lab\unpacked\agent-cli-*").FullName; $pd = (Get-ChildItem "$lab\unpacked\agent-desktop-*").FullName
    Check 'the command line package has nothing of the desktop app, and the other way round' (-not (Test-Path "$pc\agent-desktop.exe") -and -not (Test-Path "$pd\agent.exe"))

    Write-Host 'Only the command line'
    Start-Over
    $r = Invoke-Setup $pc
    Check 'it installs' ($r.code -eq 0 -and (Test-Path "$cli\agent.exe") -and (Test-Entry 'agent-cli'))
    Check 'its folder is on the PATH, and what was there stays as it was' ((Get-TestPath) -eq "%USERPROFILE%\bin;C:\Tools;$cli")
    Check 'nothing of the desktop app is there' (-not (Test-Path $app) -and -not (Test-Path $link) -and -not (Test-Entry 'agent-desktop'))
    $s = & "$cli\agent.exe" status | Out-String
    Check 'it runs, with data of its own in the usual place' ($LASTEXITCODE -eq 0 -and $s.Contains('LocalCodingAgent') -and $s.Contains('not set up'))
    Check 'abl works by its short name' ((cmd /c "`"$cli\abl.cmd`" 2>&1" | Out-String) -match 'Choose a model first')
    & "$cli\agent.exe" theme ryu | Out-Null
    $r = Invoke-Setup $cli @('-Remove')
    Check 'it goes away completely' ($r.code -eq 0 -and -not (Test-Path $cli) -and -not (Test-Entry 'agent-cli') -and (Get-TestPath) -eq '%USERPROFILE%\bin;C:\Tools')
    Check 'and your data stays' ((Test-Path "$data\settings.json") -and $r.text.Contains('are still in'))

    Write-Host 'Only the desktop app'
    Start-Over
    $r = Invoke-Setup $pd
    Check 'it installs' ($r.code -eq 0 -and (Test-Path "$app\agent-desktop.exe") -and (Test-Entry 'agent-desktop'))
    Check 'it is in the start menu, and the PATH is left alone' ((Test-Path $link) -and (Get-TestPath) -eq '%USERPROFILE%\bin;C:\Tools')
    Check 'nothing of the command line is there' (-not (Test-Path $cli) -and -not (Test-Entry 'agent-cli'))
    Check 'the eye, the sandbox helper and the profiles came along' ((Test-Path "$app\packages\eye-*.zip") -and (Test-Path "$app\tools\agent-sandbox.exe") -and (Test-Path "$app\profiles\*.gguf"))
    $r = Invoke-Setup $app @('-Remove')
    Check 'it goes away completely' ($r.code -eq 0 -and -not (Test-Path $app) -and -not (Test-Path $link) -and -not (Test-Entry 'agent-desktop'))

    Write-Host 'Both, and then only one'
    Start-Over
    Invoke-Setup $pd | Out-Null
    $r = Invoke-Setup $pc
    Check 'the second one says that they share their data' ($r.code -eq 0 -and $r.text.Contains('same sessions, settings and models'))
    $r = Invoke-Setup $cli @('-Remove')
    Check 'without the command line the desktop app is still complete' ($r.code -eq 0 -and (Test-Path "$app\agent-desktop.exe") -and (Test-Path "$app\tools\capture.exe") -and (Test-Path $link) -and (Test-Entry 'agent-desktop'))
    Invoke-Setup $pc | Out-Null
    $r = Invoke-Setup $app @('-Remove')
    Check 'without the desktop app the command line still works' ($r.code -eq 0 -and (& "$cli\agent.exe" --version) -match '^agent \d' -and (Get-TestPath).EndsWith($cli))

    Write-Host 'Updates'
    Start-Over
    # an installation from before there were packages, which shares the data of an app somewhere else
    New-Item -ItemType Directory -Force $cli | Out-Null
    Copy-Item "$env:SystemRoot\System32\PING.EXE" "$cli\agent.exe"
    Set-Content "$cli\agent.home" "$lab\elsewhere" -Encoding utf8
    $running = Start-Process "$cli\agent.exe" '-n 60 127.0.0.1' -WindowStyle Hidden -PassThru
    Start-Sleep 1
    $r = Invoke-Setup $pc
    Check 'it updates while the old one is running, which goes on' ($r.code -eq 0 -and -not $running.HasExited -and $r.text.Contains('Updated') -and (& "$cli\agent.exe" --version) -match '^agent \d')
    Check 'and keeps the folder its data is in' ((& "$cli\agent.exe" status | Out-String).Contains('elsewhere'))
    Check 'the PATH has it once' (([regex]::Matches((Get-TestPath), [regex]::Escape($cli))).Count -eq 1)
    $r = Invoke-Setup $cli @('-Remove')
    Check 'it is not removed while it runs' ($r.code -ne 0 -and (Test-Path "$cli\agent.exe"))
    $running.Kill(); $running.WaitForExit()
    $r = Invoke-Setup $pc
    Check 'the next update clears away what was left of it' (-not (Get-ChildItem $cli -Filter '*.old'))
    $r = Invoke-Setup $cli @('-Remove')
    Check 'afterwards it goes' ($r.code -eq 0 -and -not (Test-Path $cli))

    Write-Host 'The real computer'
    Check 'your own PATH is as it was' ([string](Get-Item 'HKCU:\Environment').GetValue('Path', '', 'DoNotExpandEnvironmentNames') -eq $before)
} finally {
    if ($running -and -not $running.HasExited) { $running.Kill() }
    if (Test-Path $hive) { Remove-Item $hive -Recurse }
    Remove-Item $lab -Recurse -Force -ErrorAction SilentlyContinue
}
Write-Host "$($script:ok) ok, $($script:bad) failed"
exit [int]($script:bad -gt 0)
