# Builds the release binary and produces dist\MatrixRain-<version>-win64.zip
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
Push-Location $root
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
    $ver = (Select-String -Path 'Cargo.toml' -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value
    $stage = Join-Path $root "dist\stage\MatrixRain-$ver"
    if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
    New-Item -ItemType Directory -Force -Path $stage | Out-Null
    Copy-Item 'target\release\matrix-rain.exe' (Join-Path $stage 'MatrixRain.scr')
    Copy-Item 'scripts\install.ps1' $stage
    Copy-Item 'scripts\uninstall.ps1' $stage
    Copy-Item 'README.md' $stage
    Copy-Item 'LICENSE' $stage
    $zip = Join-Path $root "dist\MatrixRain-$ver-win64.zip"
    if (Test-Path $zip) { Remove-Item $zip -Force }
    Compress-Archive -Path (Join-Path $stage '*') -DestinationPath $zip
    Remove-Item $stage -Recurse -Force
    Write-Host "Wrote $zip"
} finally {
    Pop-Location
}
