# FrameForge - Production Build & Packaging Script for Windows 11 x64
# Usage:
#   powershell -ExecutionPolicy Bypass -File build.ps1
#   powershell -ExecutionPolicy Bypass -File build.ps1 -SkipBuild

param(
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"

Write-Host "==========================================================" -ForegroundColor Cyan
Write-Host "   FRAMEFORGE - NATIVE PRO VIDEO EDITOR PACKAGING SCRIPT  " -ForegroundColor Cyan
Write-Host "==========================================================" -ForegroundColor Cyan

if (-not $SkipBuild) {
    # 1. Generate Assets (Icon, LUTs, Stickers)
    Write-Host "[1/6] Generating built-in assets..." -ForegroundColor Yellow
    & "$env:USERPROFILE\.cargo\bin\cargo.exe" run --bin gen_assets
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

    # 2. Build Release Executable
    Write-Host "[2/6] Compiling FrameForge in Release mode (LTO Thin, Opt 3)..." -ForegroundColor Yellow
    & "$env:USERPROFILE\.cargo\bin\cargo.exe" build --release
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} else {
    Write-Host "[1-2/6] Skipping asset generation & cargo build (-SkipBuild)." -ForegroundColor DarkGray
}

$DistDir = "dist\FrameForge"
if (Test-Path $DistDir) {
    Remove-Item -Recurse -Force $DistDir
}
New-Item -ItemType Directory -Force -Path "$DistDir\assets", "$DistDir\models" | Out-Null

# 3. Copy Executable
Write-Host "[3/6] Copying FrameForge.exe..." -ForegroundColor Yellow
Copy-Item "target\release\FrameForge.exe" "$DistDir\"

# 4. Copy Assets (Fonts, Icons, LUTs, Stickers — excluding synthetic test clips)
Write-Host "[4/6] Copying Assets (Fonts, Icons, LUTs, Stickers)..." -ForegroundColor Yellow
Get-ChildItem -Path "assets" | Where-Object { $_.Name -ne "test" } | ForEach-Object {
    Copy-Item -Recurse $_.FullName "$DistDir\assets\"
}

# 5. Copy Bundled FFmpeg (once, beside FrameForge.exe) & Models Documentation
Write-Host "[5/6] Bundling FFmpeg binaries & documentation..." -ForegroundColor Yellow
if (Test-Path "dist\ffmpeg\ffmpeg.exe") {
    Copy-Item "dist\ffmpeg\ffmpeg.exe" "$DistDir\"
    Copy-Item "dist\ffmpeg\ffprobe.exe" "$DistDir\"
} else {
    Write-Host "WARNING: dist\ffmpeg\ffmpeg.exe not found! End users will need FFmpeg on PATH." -ForegroundColor Red
}

$ModelsReadme = @"
# FrameForge AI Models Directory
Place offline model files here or let FrameForge download them automatically on first use:
- ggml-base.en.bin (Whisper Auto-Captions)
- rmbg-1.4.onnx (Background Removal & Matting)
Models are stored at %LOCALAPPDATA%\FrameForge\models
"@
Set-Content -Path "$DistDir\models\README.txt" -Value $ModelsReadme

Copy-Item "README.md" "$DistDir\" -ErrorAction SilentlyContinue
Copy-Item "SHORTCUTS.md" "$DistDir\" -ErrorAction SilentlyContinue
Copy-Item "DECISIONS.md" "$DistDir\" -ErrorAction SilentlyContinue

# 6. Create Portable ZIP + Inno Setup Windows Installer
Write-Host "[6/6] Building portable ZIP and Windows installer..." -ForegroundColor Yellow
$ZipPath = "dist\FrameForge-1.0.0-win64-portable.zip"
if (Test-Path $ZipPath) {
    Remove-Item -Force $ZipPath
}
Compress-Archive -Path "$DistDir" -DestinationPath "$ZipPath" -CompressionLevel Optimal
Write-Host "Portable ZIP created: $ZipPath" -ForegroundColor Green

$IsccCandidates = @(
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
)
$IsccPath = $IsccCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $IsccPath) {
    $cmd = Get-Command iscc -ErrorAction SilentlyContinue
    if ($cmd) { $IsccPath = $cmd.Source }
}

if ($IsccPath -and (Test-Path "installer.iss")) {
    Write-Host "Compiling installer with: $IsccPath" -ForegroundColor Yellow
    & $IsccPath "installer.iss"
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    Write-Host "Installer created: dist\FrameForge-Setup-1.0.0-x64.exe" -ForegroundColor Green
} else {
    Write-Host "NOTE: Inno Setup (ISCC.exe) not found — skipped Setup.exe generation." -ForegroundColor Yellow
}

Write-Host "==========================================================" -ForegroundColor Green
Write-Host "PACKAGING COMPLETE!" -ForegroundColor Green
Write-Host "  Folder:    $DistDir" -ForegroundColor Green
Write-Host "  Portable:  $ZipPath" -ForegroundColor Green
if (Test-Path "dist\FrameForge-Setup-1.0.0-x64.exe") {
    Write-Host "  Installer: dist\FrameForge-Setup-1.0.0-x64.exe" -ForegroundColor Green
}
Write-Host "==========================================================" -ForegroundColor Green
