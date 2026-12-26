<#
.SYNOPSIS
    Builds a complete BorrieVI GitHub Release (BorrieVI-Setup.exe + BorrieVI-win64.zip + SHA256SUMS.txt)
    ready to upload to https://github.com/vxltsk/borrievi/releases
#>
param(
    [switch]$SkipBuild
)

$ErrorActionPreference = "Stop"
$Root = "C:\Users\borrie\scarlett-recomp"
$ReleaseDir = Join-Path $Root "release"
$StageDir = Join-Path $ReleaseDir "stage"

if (-not $SkipBuild) {
    Write-Host "[1/4] Building BorrieVI frontend & launcher..." -ForegroundColor Cyan
    Push-Location (Join-Path $Root "borrie-launcher")
    npm run build
    if ($LASTEXITCODE -ne 0) { throw "Frontend build failed" }
    Pop-Location

    cargo build --release --manifest-path (Join-Path $Root "borrie-launcher\src-tauri\Cargo.toml")
    if ($LASTEXITCODE -ne 0) { throw "Rust launcher build failed" }

    Get-Process -Name "BorrieVI" -ErrorAction SilentlyContinue | Stop-Process -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 300
    Copy-Item (Join-Path $Root "borrie-launcher\src-tauri\target\release\BorrieVI.exe") (Join-Path $Root "BorrieVI.exe") -Force
}

Write-Host "[2/4] Building BorrieVI-Setup.exe (Inno Setup)..." -ForegroundColor Cyan
$iscc = "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
if (-not (Test-Path $iscc)) { $iscc = "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" }
& $iscc (Join-Path $Root "installer\BorrieVI.iss") | Out-Null
if ($LASTEXITCODE -ne 0) { throw "Inno Setup build failed" }

Write-Host "[3/4] Packaging BorrieVI-win64.zip (auto-update payload)..." -ForegroundColor Cyan
Remove-Item $ReleaseDir -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Path (Join-Path $StageDir "runtime") -Force | Out-Null

Copy-Item (Join-Path $Root "BorrieVI.exe") $StageDir -Force
Copy-Item (Join-Path $Root "BorrieVI.ico") $StageDir -Force
Copy-Item (Join-Path $Root "runtime\scarlett-engine.exe") (Join-Path $StageDir "runtime") -Force
Copy-Item (Join-Path $Root "runtime\SDL3.dll") (Join-Path $StageDir "runtime") -Force
foreach ($sub in @("D3D12", "dlss", "fsr", "mfg", "streamline", "shaders", "shader-replace", "ultrawide")) {
    $src = Join-Path $Root "runtime\$sub"
    if (Test-Path $src) {
        Copy-Item $src (Join-Path $StageDir "runtime\$sub") -Recurse -Force
    }
}

$zipPath = Join-Path $ReleaseDir "BorrieVI-win64.zip"
Compress-Archive -Path "$StageDir\*" -DestinationPath $zipPath -CompressionLevel Optimal -Force
Copy-Item (Join-Path $Root "installer\BorrieVI-Setup.exe") (Join-Path $ReleaseDir "BorrieVI-Setup.exe") -Force
Remove-Item $StageDir -Recurse -Force

Write-Host "[4/4] Generating SHA256SUMS.txt..." -ForegroundColor Cyan
$sums = @()
foreach ($file in @("BorrieVI-win64.zip", "BorrieVI-Setup.exe")) {
    $full = Join-Path $ReleaseDir $file
    $hash = (Get-FileHash -Path $full -Algorithm SHA256).Hash.ToLowerInvariant()
    $sums += "$hash  $file"
}
Set-Content -Path (Join-Path $ReleaseDir "SHA256SUMS.txt") -Value ($sums -join "`n") -Encoding ASCII

Write-Host ""
Write-Host "Release ready in: $ReleaseDir" -ForegroundColor Green
Get-ChildItem $ReleaseDir | Select-Object Name, @{Name='MB';Expression={[math]::Round($_.Length/1MB, 2)}} | Format-Table -AutoSize
Write-Host "Upload all 3 files to: https://github.com/vxltsk/borrievi/releases/new (tag e.g. v1.0.0)" -ForegroundColor Yellow
