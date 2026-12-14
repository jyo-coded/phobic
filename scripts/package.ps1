# Makes the packages that people install: the command line, the desktop app, or both. Each is complete on its own.
#
#   .\scripts\package.ps1                both
#   .\scripts\package.ps1 -Only cli      only the command line
#   .\scripts\package.ps1 -Only desktop  only the desktop app
#
# The result is in release\: a folder and a zip for each, and SHA256SUMS. Nothing is published.
param([ValidateSet('both', 'cli', 'desktop')][string]$Only = 'both', [switch]$NoBuild)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$out = Join-Path $root 'release'
# The compiler writes the paths of source files into a program, and with them the name of whoever built it. Packages are
# built with neutral names instead, in a folder of their own so that everyday builds stay as they are.
$built = Join-Path $root 'target\package'
$bin = Join-Path $built 'release'
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=~", "--remap-path-prefix=$root=." -join [char]0x1f
function Run($what, [scriptblock]$do) { & $do; if ($LASTEXITCODE -ne 0) { throw "$what failed" } }

# built by spikes\toggle\capture\build.py against the engine; the first copy of this repository has it
$main = (git -C $root worktree list --porcelain | Select-String '^worktree (.+)$' | Select-Object -First 1).Matches.Groups[1].Value
$capture = "$root\.dev\build\capture.exe", "$main\.dev\build\capture.exe" | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $capture) { throw 'capture.exe is missing: run spikes\toggle\capture\build.py first. Without it nobody could build an abliteration file.' }

$version = [regex]::Match((Get-Content "$root\Cargo.toml" -Raw), '(?m)^version = "(.+?)"').Groups[1].Value
$window = (Get-Content "$root\crates\desktop\tauri.conf.json" -Raw | ConvertFrom-Json).version
$all = @(
    @{
        id = 'phobic-cli'; title = 'PHOBIC, command line'; version = $version; folder = 'phobic'; exe = 'phobic.exe'; path = $true; crates = 'phobic-cli', 'phobic-sandbox'
        next = 'Open a new terminal, go to any project folder, and type: phobic'
        # what it was called before 2026-12-14: an installation of that is taken over
        was = @{ id = 'agent-cli'; folder = 'agent'; exe = 'agent.exe' }
    },
    @{
        id = 'phobic-desktop'; title = 'PHOBIC'; version = $window; folder = 'phobic-desktop'; exe = 'phobic-desktop.exe'; shortcut = 'PHOBIC'; webview = $true; crates = 'phobic-desktop', 'phobic-sandbox'
        next = 'It is in the start menu: PHOBIC'
        was = @{ id = 'agent-desktop'; folder = 'agent-desktop'; exe = 'agent-desktop.exe'; shortcut = 'Local Coding Agent' }
    }
) | Where-Object { $Only -eq 'both' -or $_.id -eq "phobic-$Only" }

New-Item -ItemType Directory -Force $out | Out-Null
foreach ($p in $all) {
    Write-Host "== $($p.id) $($p.version)"
    if (-not $NoBuild) {
        if ($p.id -eq 'phobic-desktop') {
            Push-Location "$root\crates\desktop\ui"
            if (-not (Test-Path node_modules)) { Run 'npm ci' { npm ci --no-audit --no-fund } }
            Run 'the interface' { npm run build }
            Pop-Location
        }
        Push-Location $root
        Run 'cargo build' { cargo build --release --target-dir $built ($p.crates | ForEach-Object { '-p', $_ }) }
        Pop-Location
    }
    $dir = Join-Path $out "$($p.id)-$($p.version)-windows-x64"
    if (Test-Path $dir) { Remove-Item $dir -Recurse -Force }
    New-Item -ItemType Directory -Force $dir, "$dir\tools", "$dir\profiles" | Out-Null
    Copy-Item "$bin\$($p.exe)" $dir
    Copy-Item "$bin\phobic-sandbox.exe", $capture "$dir\tools"
    Copy-Item "$root\assets\profiles\*" "$dir\profiles"
    Copy-Item "$root\LICENSE", "$root\NOTICE" $dir
    $files = @($p.exe, 'tools', 'profiles', 'LICENCES.txt', 'LICENSE', 'NOTICE')
    if ($p.id -eq 'phobic-cli') {
        # the short command
        Set-Content "$dir\abl.cmd" '@"%~dp0phobic.exe" abl %*' -Encoding ascii
        Copy-Item "$root\docs\cli.md" "$dir\MANUAL.md"
        $files += 'abl.cmd', 'MANUAL.md'
    } else {
        New-Item -ItemType Directory -Force "$dir\packages" | Out-Null
        Copy-Item "$root\crates\desktop\ui\pack\*.zip" "$dir\packages"
        $files += 'packages'
    }
    Push-Location $root
    Run 'the licence texts' { python scripts\licences.py --texts ($p.crates -join ',') "$dir\LICENCES.txt" }
    Run 'the check of system files' { python scripts\imports.py "$dir\$($p.exe)" "$dir\tools\phobic-sandbox.exe" "$dir\tools\capture.exe" }
    Pop-Location
    [ordered]@{ id = $p.id; title = $p.title; version = $p.version; folder = $p.folder; exe = $p.exe; path = [bool]$p.path; shortcut = $p.shortcut; webview = [bool]$p.webview; next = $p.next; files = $files; was = $p.was } | ConvertTo-Json | Set-Content "$dir\setup.json" -Encoding utf8
    Copy-Item "$PSScriptRoot\installer\install.ps1", "$PSScriptRoot\installer\Install.cmd" $dir
    # none of my own data gets out
    if (Get-ChildItem $dir -Recurse -Include 'phobic.home', 'agent.home', 'portable', 'settings.json', '*.db') { throw 'The package contains data of this computer.' }
    $private = [regex]::Escape($env:USERNAME), [regex]::Escape((Split-Path $root -Leaf)) -join '|'
    foreach ($f in Get-ChildItem $dir -Recurse -File) {
        $n = [regex]::Matches([Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($f.FullName)), $private, 'IgnoreCase').Count
        if ($n) { throw "$($f.Name) contains the name of this computer's user or folder, $n times." }
    }
    if (Test-Path "$dir.zip") { Remove-Item "$dir.zip" }
    Compress-Archive "$dir" "$dir.zip"
}
Push-Location $out
$sums = Get-ChildItem *.zip | ForEach-Object { "$((Get-FileHash $_ -Algorithm SHA256).Hash.ToLower())  $($_.Name)`n" }
[IO.File]::WriteAllText((Join-Path $out 'SHA256SUMS'), -join $sums) # line ends that every checking tool understands
Get-ChildItem *.zip | Format-Table Name, @{ n = 'MB'; e = { [math]::Round($_.Length / 1MB, 1) } } -AutoSize
Pop-Location
