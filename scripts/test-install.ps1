# Installs the packages from release\ the way people would, and looks at what happens: each alone, both together, updates,
# and removing one while the other stays. Everything goes into folders and a part of the registry made for this, which are
# deleted at the end: your own installation, your PATH and your data are not touched.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$zips = Get-ChildItem "$root\release\phobic-*.zip"
if ($zips.Count -ne 2) { throw 'Make both packages first: .\scripts\package.ps1' }
$lab = Join-Path ([IO.Path]::GetTempPath()) "phobic-install-$PID"
$hive = 'HKCU:\Software\phobic-install-test'
$before = [string](Get-Item 'HKCU:\Environment').GetValue('Path', '', 'DoNotExpandEnvironmentNames')
$env:LOCALAPPDATA = "$lab\Local"; $env:APPDATA = "$lab\Roaming"
Remove-Item Env:PHOBIC_HOME, Env:PHOBIC_CAPTURE, Env:AGENT_HOME, Env:AGENT_CAPTURE -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $env:LOCALAPPDATA, $env:APPDATA | Out-Null
$cli = "$env:LOCALAPPDATA\Programs\phobic"; $app = "$env:LOCALAPPDATA\Programs\phobic-desktop"; $data = "$env:LOCALAPPDATA\PHOBIC"
$link = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\PHOBIC.lnk"
$script:ok = 0; $script:bad = 0
function Check($what, [bool]$holds) { if ($holds) { $script:ok++; Write-Host "  ok    $what" } else { $script:bad++; Write-Host "  FAIL  $what" -ForegroundColor Red } }
function Start-Over {
    foreach ($d in $cli, $app, $data, "$lab\Local\LocalCodingAgent", "$lab\Local\Programs", "$lab\Roaming\Microsoft") { if (Test-Path $d) { Remove-Item $d -Recurse -Force } }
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
    $pc = (Get-ChildItem "$lab\unpacked\phobic-cli-*").FullName; $pd = (Get-ChildItem "$lab\unpacked\phobic-desktop-*").FullName
    Check 'the command line package has nothing of the desktop app, and the other way round' (-not (Test-Path "$pc\phobic-desktop.exe") -and -not (Test-Path "$pd\phobic.exe"))

    Write-Host 'Only the command line'
    Start-Over
    $r = Invoke-Setup $pc
    Check 'it installs' ($r.code -eq 0 -and (Test-Path "$cli\phobic.exe") -and (Test-Entry 'phobic-cli'))
    Check 'its folder is on the PATH, and what was there stays as it was' ((Get-TestPath) -eq "%USERPROFILE%\bin;C:\Tools;$cli")
    Check 'nothing of the desktop app is there' (-not (Test-Path $app) -and -not (Test-Path $link) -and -not (Test-Entry 'phobic-desktop'))
    $s = & "$cli\phobic.exe" status | Out-String
    Check 'it runs, with data of its own in the usual place' ($LASTEXITCODE -eq 0 -and $s.Contains('PHOBIC') -and $s.Contains('not set up'))
    Check 'abl works by its short name' ((cmd /c "`"$cli\abl.cmd`" 2>&1" | Out-String) -match 'Choose a model first')
    & "$cli\phobic.exe" theme ryu | Out-Null
    $r = Invoke-Setup $cli @('-Remove')
    Check 'it goes away completely' ($r.code -eq 0 -and -not (Test-Path $cli) -and -not (Test-Entry 'phobic-cli') -and (Get-TestPath) -eq '%USERPROFILE%\bin;C:\Tools')
    Check 'and your data stays' ((Test-Path "$data\settings.json") -and $r.text.Contains('are still in'))

    Write-Host 'Only the desktop app'
    Start-Over
    $r = Invoke-Setup $pd
    Check 'it installs' ($r.code -eq 0 -and (Test-Path "$app\phobic-desktop.exe") -and (Test-Entry 'phobic-desktop'))
    Check 'it is in the start menu, and the PATH is left alone' ((Test-Path $link) -and (Get-TestPath) -eq '%USERPROFILE%\bin;C:\Tools')
    Check 'nothing of the command line is there' (-not (Test-Path $cli) -and -not (Test-Entry 'phobic-cli'))
    Check 'the eye, the sandbox helper and the profiles came along' ((Test-Path "$app\packages\eye-*.zip") -and (Test-Path "$app\tools\phobic-sandbox.exe") -and (Test-Path "$app\profiles\*.gguf"))
    $r = Invoke-Setup $app @('-Remove')
    Check 'it goes away completely' ($r.code -eq 0 -and -not (Test-Path $app) -and -not (Test-Path $link) -and -not (Test-Entry 'phobic-desktop'))

    Write-Host 'Both, and then only one'
    Start-Over
    Invoke-Setup $pd | Out-Null
    $r = Invoke-Setup $pc
    Check 'the second one says that they share their data' ($r.code -eq 0 -and $r.text.Contains('same sessions, settings and models'))
    $r = Invoke-Setup $cli @('-Remove')
    Check 'without the command line the desktop app is still complete' ($r.code -eq 0 -and (Test-Path "$app\phobic-desktop.exe") -and (Test-Path "$app\tools\capture.exe") -and (Test-Path $link) -and (Test-Entry 'phobic-desktop'))
    Invoke-Setup $pc | Out-Null
    $r = Invoke-Setup $app @('-Remove')
    Check 'without the desktop app the command line still works' ($r.code -eq 0 -and (& "$cli\phobic.exe" --version) -match '^phobic \d' -and (Get-TestPath).EndsWith($cli))

    Write-Host 'Updates'
    Start-Over
    # an installation from before there were packages, which shares the data of an app somewhere else
    New-Item -ItemType Directory -Force $cli | Out-Null
    Copy-Item "$env:SystemRoot\System32\PING.EXE" "$cli\phobic.exe"
    Set-Content "$cli\phobic.home" "$lab\elsewhere" -Encoding utf8
    $running = Start-Process "$cli\phobic.exe" '-n 60 127.0.0.1' -WindowStyle Hidden -PassThru
    Start-Sleep 1
    $r = Invoke-Setup $pc
    Check 'it updates while the old one is running, which goes on' ($r.code -eq 0 -and -not $running.HasExited -and $r.text.Contains('Updated') -and (& "$cli\phobic.exe" --version) -match '^phobic \d')
    Check 'and keeps the folder its data is in' ((& "$cli\phobic.exe" status | Out-String).Contains('elsewhere'))
    Check 'the PATH has it once' (([regex]::Matches((Get-TestPath), [regex]::Escape($cli))).Count -eq 1)
    $r = Invoke-Setup $cli @('-Remove')
    Check 'it is not removed while it runs' ($r.code -ne 0 -and (Test-Path "$cli\phobic.exe"))
    $running.Kill(); $running.WaitForExit()
    $r = Invoke-Setup $pc
    Check 'the next update clears away what was left of it' (-not (Get-ChildItem $cli -Filter '*.old'))
    $r = Invoke-Setup $cli @('-Remove')
    Check 'afterwards it goes' ($r.code -eq 0 -and -not (Test-Path $cli))

    Write-Host 'From before it was called PHOBIC'
    Start-Over
    $oldcli = "$env:LOCALAPPDATA\Programs\agent"; $oldapp = "$env:LOCALAPPDATA\Programs\agent-desktop"; $olddata = "$env:LOCALAPPDATA\LocalCodingAgent"
    $entries = "$hive\Software\Microsoft\Windows\CurrentVersion\Uninstall"; $oldlink = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Local Coding Agent.lnk"
    New-Item -ItemType Directory -Force $oldcli, "$oldcli\tools", $oldapp, $olddata, (Split-Path $oldlink) | Out-Null
    Copy-Item "$env:SystemRoot\System32\PING.EXE" "$oldcli\agent.exe"; Copy-Item "$oldcli\agent.exe" "$oldapp\agent-desktop.exe"
    Set-Content "$oldcli\setup.json" '{ "files": ["agent.exe", "tools"] }'; Set-Content "$oldcli\notes.txt" 'mine'; Set-Content $oldlink 'x'
    Set-Content "$olddata\settings.json" '{ "theme": "dark", "effects": { "scheme": "ryu" } }' -Encoding ascii
    foreach ($p in ('agent-cli', $oldcli), ('agent-desktop', $oldapp)) { New-Item "$entries\$($p[0])" -Force | Out-Null; Set-ItemProperty "$entries\$($p[0])" InstallLocation $p[1] }
    Set-ItemProperty "$hive\Environment" Path "C:\Tools;$oldcli" -Type ExpandString
    $r = Invoke-Setup $pc
    Check 'the old command line is replaced, and a file of yours in its folder stays' ($r.code -eq 0 -and (Test-Path "$cli\phobic.exe") -and -not (Test-Path "$oldcli\agent.exe") -and -not (Test-Path "$oldcli\tools") -and (Test-Path "$oldcli\notes.txt") -and -not (Test-Entry 'agent-cli') -and (Test-Entry 'phobic-cli'))
    Check 'the PATH leads to the new one only' ((Get-TestPath) -eq "C:\Tools;$cli")
    $s = & "$cli\phobic.exe" status | Out-String
    Check 'it goes on with the settings and the folder it had' ($s.Contains('LocalCodingAgent') -and (& "$cli\phobic.exe" settings scheme | Out-String).Contains('ryu') -and -not (Test-Path $data))
    Check 'the old command still works' ((cmd /c "`"$cli\agent.cmd`" --version 2>&1" | Out-String) -match '^phobic \d')
    $r = Invoke-Setup $pd
    Check 'the old desktop app is replaced, too' ($r.code -eq 0 -and (Test-Path "$app\phobic-desktop.exe") -and -not (Test-Path $oldapp) -and -not (Test-Path $oldlink) -and (Test-Path $link) -and -not (Test-Entry 'agent-desktop'))
    $r = Invoke-Setup $cli @('-Remove')
    Check 'removing it leaves nothing behind, and tells where the data is' ($r.code -eq 0 -and -not (Test-Path $cli) -and $r.text.Contains('LocalCodingAgent') -and (Test-Path "$olddata\settings.json"))

    Write-Host 'The real computer'
    Check 'your own PATH is as it was' ([string](Get-Item 'HKCU:\Environment').GetValue('Path', '', 'DoNotExpandEnvironmentNames') -eq $before)
} finally {
    if ($running -and -not $running.HasExited) { $running.Kill() }
    if (Test-Path $hive) { Remove-Item $hive -Recurse }
    Remove-Item $lab -Recurse -Force -ErrorAction SilentlyContinue
}
Write-Host "$($script:ok) ok, $($script:bad) failed"
exit [int]($script:bad -gt 0)
