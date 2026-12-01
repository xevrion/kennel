# Removes what install.ps1 put in place:
#   irm https://getkennel.dev/uninstall.ps1 | iex
# Your tabs and settings stay in Kennel's state folder, and no Claude or
# Codex session is touched.
$ErrorActionPreference = "Stop"

$dir = Join-Path $env:LOCALAPPDATA "Programs\kennel"
$programs = [Environment]::GetFolderPath("Programs")

if (Get-Process -Name "kennel-desktop" -ErrorAction SilentlyContinue) {
    Write-Host "kennel: Kennel is running. Quit it first (the tray icon's menu, Quit Kennel), then run this again." -ForegroundColor Red
    exit 1
}
if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
# Kennel.lnk, or kennel.lnk from an install before the rename.
foreach ($name in "Kennel.lnk", "kennel.lnk") {
    $link = Join-Path $programs $name
    if (Test-Path $link) { Remove-Item -Force $link }
}
$userPath = [Environment]::GetEnvironmentVariable("Path", "User")
if ($userPath) {
    $kept = $userPath.Split(";") | Where-Object { $_ -and $_ -ne $dir }
    [Environment]::SetEnvironmentVariable("Path", ($kept -join ";"), "User")
}
# The name Windows shows on Kennel's notifications, which it wrote the first
# time one showed.
Remove-Item -Path "HKCU:\Software\Classes\AppUserModelId\io.github.xevrion.kennel" -Recurse -ErrorAction SilentlyContinue
Write-Host "Removed Kennel. Your tabs and settings are still in Kennel's state folder."
