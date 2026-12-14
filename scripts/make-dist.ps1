# Builds release binaries and assembles a portable app folder in dist\, with both programs, for working on them.
# What other people install is made by package.ps1.
#
#   .\scripts\make-dist.ps1                 build + assemble
#   .\scripts\make-dist.ps1 -SeedDev        also reuse the engine and model already in .dev\ (no downloads):
#                                           the engine is copied, the model is hard-linked (no extra disk space)
#
# Portable mode: a file named `portable` next to the executables makes the app keep everything in dist\home\.
param([switch]$SeedDev, [switch]$NoBuild)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dist = Join-Path $root 'dist'

if (-not $NoBuild) {
    Push-Location "$root\crates\desktop\ui"
    if (-not (Test-Path node_modules)) { npm ci --no-audit --no-fund; if ($LASTEXITCODE -ne 0) { throw 'npm ci failed' } }
    npm run build
    if ($LASTEXITCODE -ne 0) { throw 'the interface could not be built' }
    Pop-Location
    Push-Location $root
    cargo build --release -p phobic-cli -p phobic-desktop -p phobic-sandbox
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
    Pop-Location
}

New-Item -ItemType Directory -Force $dist, "$dist\profiles", "$dist\tools", "$dist\home\engines", "$dist\home\models", "$dist\home\profiles", "$dist\home\logs" | Out-Null
# the programs from before the product had its name; one that is open goes on until it is closed
foreach ($f in 'agent.exe', 'agent.exe.old', 'agent-desktop.exe', 'agent-desktop.exe.old', 'tools\agent-sandbox.exe') { Remove-Item (Join-Path $dist $f) -ErrorAction SilentlyContinue }
foreach ($exe in 'phobic.exe', 'phobic-desktop.exe') {
    $to = Join-Path $dist $exe
    Remove-Item "$to.old" -ErrorAction SilentlyContinue
    # A running program can't be replaced, but moved aside: it goes on as it is until it is closed
    try { Copy-Item "$root\target\release\$exe" $to -Force } catch { Move-Item $to "$to.old" -Force; Copy-Item "$root\target\release\$exe" $to; Write-Host "$exe is running: the new one is used after the next start" }
}
Copy-Item "$root\assets\profiles\*" "$dist\profiles\" -Force
Copy-Item "$root\target\release\phobic-sandbox.exe" "$dist\tools\" -Force
# optional packages, to install from Settings. Only the ones this build knows
New-Item -ItemType Directory -Force "$dist\packages" | Out-Null
Remove-Item "$dist\packages\*.zip"
Copy-Item "$root\crates\desktop\ui\pack\*.zip" "$dist\packages\" -Force
# The Studio's activation-capture tool (built by spikes\toggle\capture\build.py against the pinned engine's DLLs)
if (Test-Path "$root\.dev\build\capture.exe") {
    New-Item -ItemType Directory -Force "$dist\tools" | Out-Null
    Copy-Item "$root\.dev\build\capture.exe" "$dist\tools\" -Force
}
Set-Content "$dist\abl.cmd" '@"%~dp0phobic.exe" abl %*' -Encoding ascii
Set-Content -Path "$dist\portable" -Value 'Keep all data in .\home next to the app.' -Encoding utf8

if ($SeedDev) {
    $engineSrc = Join-Path $root '.dev\engines\llama-b12977-vulkan'
    $engineDst = Join-Path $dist 'home\engines\llama-b12977-vulkan'
    if ((Test-Path $engineSrc) -and -not (Test-Path "$engineDst\llama-server.exe")) {
        Copy-Item $engineSrc $engineDst -Recurse -Force
    }
    $modelSrc = Join-Path $root '.dev\models\Qwen3-4B-Instruct-2507-Q4_K_M.gguf'
    $modelDst = Join-Path $dist 'home\models\Qwen3-4B-Instruct-2507-Q4_K_M.gguf'
    if ((Test-Path $modelSrc) -and -not (Test-Path $modelDst)) {
        New-Item -ItemType HardLink -Path $modelDst -Target $modelSrc | Out-Null
    }
    if (Test-Path $modelDst) {
        $sha = (Get-FileHash -Algorithm SHA256 -LiteralPath $modelDst).Hash.ToLower()
        if ($sha -ne '3605803b982cb64aead44f6c1b2ae36e3acdb41d8e46c8a94c6533bc4c67e597') { throw "model hash mismatch: $sha" }
        $len = (Get-Item $modelDst).Length
        Set-Content -Path ($modelDst -replace '\.gguf$', '.verified') -Value "$sha $len" -NoNewline -Encoding ascii
        $settings = "$dist\home\settings.json"
        if (-not (Test-Path $settings)) {
            '{ "model": "qwen3-4b-2507", "purpose": "coding", "hardware_consent": true, "allowed_hosts": [], "blocked_hosts": [], "context": 0 }' | Set-Content -Path $settings -Encoding ascii
        }
    }
}
Get-ChildItem $dist | Format-Table Name, Length -AutoSize
Write-Host "Portable app ready in $dist. Start phobic-desktop.exe, or run phobic.exe in a terminal."
