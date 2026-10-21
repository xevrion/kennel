# Removes what install.ps1 put in place:
#   irm https://getkennel.dev/uninstall.ps1 | iex
# Your tabs and settings stay in kennel's state folder, and no Claude or
# Codex session is touched.
$ErrorActionPreference = "Stop"

$dir = Join-Path $env:LOCALAPPDATA "Programs\kennel"
$startMenu = Join-Path ([Environment]::GetFolderPath("Programs")) "kennel.lnk"

if (Get-Process -Name "kennel-desktop" -ErrorAction SilentlyContinue) {
    Write-Host "kennel: kennel is running. Quit it first (the tray icon's menu, Quit kennel), then run this again." -ForegroundColor Red
    exit 1
}
if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
if (Test-Path $startMenu) { Remove-Item -Force $startMenu }
$userPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($userPath) {
    $kept = $userPath.Split(";") | Where-Object { $_ -and $_ -ne $dir }
    [Environment]::SetEnvironmentVariable("Path", ($kept -join ";"), "User")
}
# The name Windows shows on kennel's notifications, which it wrote the first
# time one showed.
Remove-Item -Path "HKCU:\Software\Classes\AppUserModelId\io.github.xevrion.kennel" -Recurse -ErrorAction SilentlyContinue
Write-Host "removed kennel. your tabs and settings are still in kennel's state folder"
