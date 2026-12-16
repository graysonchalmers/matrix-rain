# Installs MatrixRain.scr into the Windows screensaver list and makes it the active saver.
# Copies to C:\Windows\System32 (elevating via UAC if needed) so it appears in
# Settings > Personalization > Lock screen > Screen saver.
param(
    [int]$TimeoutSec = 180,
    [switch]$NoActivate,
    [switch]$NoElevate
)

$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$src = Join-Path $here 'MatrixRain.scr'
if (-not (Test-Path $src)) { throw "MatrixRain.scr not found next to install.ps1 ($here)" }

$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)

if (-not $isAdmin) {
    if ($NoElevate) { throw 'Administrator rights are required to copy into System32. Run from an elevated prompt.' }
    Write-Host 'Requesting administrator rights (UAC)...'
    $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-TimeoutSec', $TimeoutSec)
    if ($NoActivate) { $argList += '-NoActivate' }
    $p = Start-Process -FilePath 'powershell.exe' -Verb RunAs -ArgumentList $argList -PassThru -Wait
    exit $p.ExitCode
}

$target = Join-Path $env:SystemRoot 'System32\MatrixRain.scr'
Copy-Item -LiteralPath $src -Destination $target -Force
Write-Host "Installed $target"

$key = 'HKCU:\Control Panel\Desktop'
if (-not $NoActivate) {
    Set-ItemProperty -Path $key -Name 'SCRNSAVE.EXE' -Value 'MatrixRain.scr'
    Set-ItemProperty -Path $key -Name 'ScreenSaveActive' -Value '1'
    if ($TimeoutSec -gt 0) { Set-ItemProperty -Path $key -Name 'ScreenSaveTimeOut' -Value "$TimeoutSec" }
    Write-Host "Selected 'MatrixRain' as the active screen saver (timeout ${TimeoutSec}s)."
} else {
    Write-Host "Copied only; pick 'MatrixRain' in Screen saver settings."
}
Write-Host 'Open Settings > Personalization > Lock screen > Screen saver to confirm.'
