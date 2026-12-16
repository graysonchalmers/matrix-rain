# Removes MatrixRain from the screensaver list and (if it is the active saver) clears it.
param([switch]$KeepSettings)
$ErrorActionPreference = 'Stop'
$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator)
if (-not $isAdmin) {
    $argList = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"")
    if ($KeepSettings) { $argList += '-KeepSettings' }
    $p = Start-Process -FilePath 'powershell.exe' -Verb RunAs -ArgumentList $argList -PassThru -Wait
    exit $p.ExitCode
}
$key = 'HKCU:\Control Panel\Desktop'
$cur = (Get-ItemProperty -Path $key -Name 'SCRNSAVE.EXE' -ErrorAction SilentlyContinue).'SCRNSAVE.EXE'
if ($cur -and ($cur -match 'MatrixRain\.scr$')) {
    Set-ItemProperty -Path $key -Name 'SCRNSAVE.EXE' -Value ''
    Set-ItemProperty -Path $key -Name 'ScreenSaveActive' -Value '0'
    Write-Host 'Cleared the active screen saver.'
}
$target = Join-Path $env:SystemRoot 'System32\MatrixRain.scr'
if (Test-Path $target) { Remove-Item -LiteralPath $target -Force; Write-Host "Removed $target" }
if (-not $KeepSettings) {
    $cfg = Join-Path $env:APPDATA 'MatrixRain'
    if (Test-Path $cfg) { Remove-Item -LiteralPath $cfg -Recurse -Force; Write-Host "Removed $cfg" }
}
Write-Host 'Uninstalled.'
