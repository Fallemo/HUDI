$ErrorActionPreference = 'Stop'
$src = Split-Path $PSScriptRoot -Parent
$root = Split-Path $src -Parent
$mingwBin = 'C:\Users\pirle\.local\llvm-mingw\llvm-mingw-20261117-msvcrt-x86_64\bin'
$cargoBin = 'C:\Users\pirle\.cargo\bin'
$env:PATH = "$mingwBin;$cargoBin;$env:PATH"

Push-Location $src
try {
    & "$cargoBin\cargo.exe" build --release --offline --target x86_64-pc-windows-gnu
    if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed' }
} finally {
    Pop-Location
}

$builtExe = Join-Path $src 'target\x86_64-pc-windows-gnu\release\hudi.exe'
$rootExe = Join-Path $root 'HUDI.exe'
$appDir = Join-Path $root 'app'
New-Item -ItemType Directory -Force $appDir | Out-Null

Get-Process -Name 'HUDI' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 150

try {
    Copy-Item $builtExe $rootExe -Force -ErrorAction Stop
} catch {
    $oldRootExe = Join-Path $root "HUDI.old.$([DateTimeOffset]::UtcNow.ToUnixTimeSeconds()).exe"
    Move-Item $rootExe $oldRootExe -Force
    Copy-Item $builtExe $rootExe -Force
}
Copy-Item $builtExe (Join-Path $appDir 'HUDI.exe') -Force
Copy-Item (Join-Path $root 'CITESTE-MA.txt') (Join-Path $appDir 'CITESTE-MA.txt') -Force

$sizeMb = [math]::Round((Get-Item $rootExe).Length / 1MB, 2)
Write-Host "Built HUDI.exe ($sizeMb MB) -> $rootExe"
