# Builds HUDI.exe, generates HUDI.exe.sha256 + HUDI-vX.Y.Z.zip (+ .sha256) in ..\release\,
# and with -Publish publishes the GitHub release to Fallemo/HUDI.
# Run: powershell -ExecutionPolicy Bypass -File tools\release.ps1 [-Publish]
param([switch]$Publish)
$ErrorActionPreference = 'Stop'

$src = Split-Path $PSScriptRoot -Parent
$root = Split-Path $src -Parent
$appDir = Join-Path $root 'app\HUDI'
$relDir = Join-Path $root 'release'
$gh = "$env:LOCALAPPDATA\Microsoft\WinGet\Links\gh.exe"
if (-not (Test-Path $gh)) { $gh = 'gh.exe' }
$repo = 'Fallemo/HUDI'

$cargoToml = [IO.File]::ReadAllText((Join-Path $src 'Cargo.toml'), [Text.Encoding]::UTF8)
$ver = [regex]::Match($cargoToml, '(?m)^version\s*=\s*"([0-9.]+)"').Groups[1].Value
if (-not $ver) { throw 'Could not read version from Cargo.toml' }
Write-Host "Building HUDI v$ver..."

$mingwBin = 'C:\Users\pirle\.local\llvm-mingw\llvm-mingw-20261117-msvcrt-x86_64\bin'
$cargoBin = 'C:\Users\pirle\.cargo\bin'
$cargoExe = if (Test-Path "$cargoBin\cargo.exe") { "$cargoBin\cargo.exe" } else { 'cargo.exe' }

Push-Location $src
try {
    if (Test-Path $mingwBin) {
        $env:PATH = "$mingwBin;$cargoBin;$env:PATH"
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = "$mingwBin\x86_64-w64-mingw32-gcc.exe"
        $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_AR = "$mingwBin\llvm-ar.exe"
        & $cargoExe build --release --offline --target x86_64-pc-windows-gnu
        if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed' }
        $builtExe = Join-Path $src 'target\x86_64-pc-windows-gnu\release\hudi.exe'
    } else {
        & $cargoExe build --release
        if ($LASTEXITCODE -ne 0) { throw 'Cargo build failed' }
        $builtExe = Join-Path $src 'target\release\hudi.exe'
    }
} finally {
    Pop-Location
}

Get-Process -Name 'HUDI' -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 150

if (Test-Path $appDir) { Remove-Item $appDir -Recurse -Force }
New-Item -ItemType Directory -Force $appDir, $relDir | Out-Null

$exeOut = Join-Path $appDir 'HUDI.exe'
Copy-Item $builtExe $exeOut -Force

$rootExe = Join-Path $root 'HUDI.exe'
try {
    Copy-Item $builtExe $rootExe -Force -ErrorAction Stop
} catch {
    # Running elevated HUDI.exe cannot be overwritten directly, but Windows allows renaming it!
    $oldRootExe = Join-Path $root "HUDI.old.$([DateTimeOffset]::UtcNow.ToUnixTimeSeconds()).exe"
    Move-Item $rootExe $oldRootExe -Force
    Copy-Item $builtExe $rootExe -Force
}

Copy-Item (Join-Path $root 'CITESTE-MA.txt') (Join-Path $src 'CITESTE-MA.txt') -Force
Copy-Item (Join-Path $root 'icon.png') (Join-Path $src 'assets\icon.png') -Force

foreach ($doc in @('CITESTE-MA.txt', 'README.txt', 'LICENSE')) {
    Copy-Item (Join-Path $src $doc) (Join-Path $appDir $doc) -Force
}

# Verify FileVersion & requireAdministrator manifest
$fv = (Get-Item $exeOut).VersionInfo.FileVersion
if (-not $fv.StartsWith($ver)) { throw "FileVersion ($fv) does not match Cargo.toml version ($ver) - update app.rc!" }
$bytes = [IO.File]::ReadAllBytes($exeOut)
if (-not ([Text.Encoding]::ASCII.GetString($bytes)).Contains('requireAdministrator')) {
    throw 'HUDI.exe is missing requireAdministrator manifest!'
}

# Generate HUDI.exe + HUDI.exe.sha256 (used by in-app self-updater!)
$relExe = Join-Path $relDir 'HUDI.exe'
Copy-Item $exeOut $relExe -Force
$exeHash = (Get-FileHash $relExe -Algorithm SHA256).Hash.ToLowerInvariant()
$exeShaFile = "$relExe.sha256"
[IO.File]::WriteAllText($exeShaFile, "$exeHash  HUDI.exe`n")

# Generate HUDI-vX.Y.Z.zip + .sha256
$zipName = "HUDI-v$ver.zip"
$zipPath = Join-Path $relDir $zipName
if (Test-Path $zipPath) { Remove-Item $zipPath -Force }
Compress-Archive -Path (Join-Path $appDir '*') -DestinationPath $zipPath
$zipHash = (Get-FileHash $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
$zipShaFile = "$zipPath.sha256"
[IO.File]::WriteAllText($zipShaFile, "$zipHash  $zipName`n")

Write-Host "EXE: $relExe (SHA-256: $exeHash)"
Write-Host "ZIP: $zipPath (SHA-256: $zipHash)"

if ($Publish) {
    $notes = Join-Path $relDir "notes\v$ver.md"
    if (-not (Test-Path $notes)) { throw "Missing English release notes: $notes" }
    & $gh release create "v$ver" $relExe $exeShaFile $zipPath $zipShaFile --repo $repo --title "HUDI $ver" --notes-file $notes --latest
    if ($LASTEXITCODE -ne 0) { throw 'GitHub release creation failed' }
    Write-Host "Published: https://github.com/$repo/releases/tag/v$ver"
}
