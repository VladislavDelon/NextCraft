# NextCraft Launcher - full release build.
#
# 1. Builds NextCraft Engine in release mode.
# 2. Copies nextcraft-engine.exe everywhere the launcher is guaranteed to
#    find it: next to the exe (<exe_dir>/engine/bin/) and inside portable
#    data (<exe_dir>/data/engine/bin/), plus a staging copy for the NSIS
#    bundle resource.
# 3. Builds the launcher frontend + Rust binary.
# 4. Optionally builds the NSIS installer.
#
# Run from PowerShell in the NextCraft/ repo root:
#   .\build-launcher.ps1              - portable exe + installer
#   .\build-launcher.ps1 -NoInstaller - portable exe only (faster)

param(
    [switch]$NoInstaller
)

$ErrorActionPreference = "Stop"
$root = $PSScriptRoot
Set-Location $root

Write-Host "=== [1/4] NextCraft Engine (release) ===" -ForegroundColor Cyan
cargo build --release --manifest-path engine/Cargo.toml
if ($LASTEXITCODE -ne 0) { throw "engine build failed" }

$engineExe = Join-Path $root "engine\target\release\nextcraft-engine.exe"
if (-not (Test-Path $engineExe)) { throw "engine exe missing: $engineExe" }

Write-Host "=== [2/4] Copying engine exe ===" -ForegroundColor Cyan
# Staging for the bundle resource (tauri.conf.json -> engine-bin/nextcraft-engine.exe)
$stageDir = Join-Path $root "launcher\src-tauri\engine-bin"
New-Item -ItemType Directory -Force -Path $stageDir | Out-Null
Copy-Item $engineExe (Join-Path $stageDir "nextcraft-engine.exe") -Force

# Portable layout: <launcher_exe_dir>/data/engine/bin/
$dataBin = Join-Path $root "launcher\src-tauri\target\release\data\engine\bin"
New-Item -ItemType Directory -Force -Path $dataBin | Out-Null
Copy-Item $engineExe (Join-Path $dataBin "nextcraft-engine.exe") -Force

Write-Host "=== [3/4] NextCraft Launcher (frontend + rust) ===" -ForegroundColor Cyan
Set-Location (Join-Path $root "launcher")
npm run build
if ($LASTEXITCODE -ne 0) { throw "frontend build failed" }
cargo build --release --manifest-path src-tauri/Cargo.toml
if ($LASTEXITCODE -ne 0) { throw "launcher build failed" }

# Ensure the engine exe is in portable data after the final build too
New-Item -ItemType Directory -Force -Path $dataBin | Out-Null
Copy-Item $engineExe (Join-Path $dataBin "nextcraft-engine.exe") -Force

if ($NoInstaller) {
    Write-Host "=== Done (no installer) ===" -ForegroundColor Green
    Write-Host "Launcher: launcher\src-tauri\target\release\nextcraft-launcher.exe"
    exit 0
}

Write-Host "=== [4/4] NSIS installer ===" -ForegroundColor Cyan
npm run tauri build
if ($LASTEXITCODE -ne 0) { throw "installer build failed" }

Write-Host "=== Done ===" -ForegroundColor Green
Write-Host "Launcher:  launcher\src-tauri\target\release\nextcraft-launcher.exe"
Get-ChildItem (Join-Path $root "launcher\src-tauri\target\release\bundle\nsis") -Filter *.exe -ErrorAction SilentlyContinue |
    ForEach-Object { Write-Host "Installer: $($_.FullName)" }
