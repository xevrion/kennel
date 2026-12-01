# Kennel's installer for Windows, in PowerShell:
#   irm https://getkennel.dev/install.ps1 | iex
#
# Downloads the newest release from GitHub, checks it against the release's
# SHA256SUMS, and installs it for your user only, with no admin rights:
# Kennel goes in %LOCALAPPDATA%\Programs\kennel, a Start menu entry makes it
# searchable and pinnable, and its folder joins your user PATH so
# `kennel-desktop` works in a terminal. Running it again installs the newest
# version over the old one; your tabs and settings stay where they are. The
# source of this script is site/public/install.ps1 in the repository.
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$repo = "https://github.com/xevrion/kennel"
# KENNEL_RELEASE_URL points at another folder of release files, for testing.
$base = if ($env:KENNEL_RELEASE_URL) { $env:KENNEL_RELEASE_URL } else { "$repo/releases/latest/download" }
$dir = Join-Path $env:LOCALAPPDATA "Programs\kennel"
$startMenu = Join-Path ([Environment]::GetFolderPath("Programs")) "Kennel.lnk"
# The id Kennel's notifications go by (gpui_notify::APP_ID); the shortcut
# carries it so they show Kennel's name and icon.
$appId = "io.github.xevrion.kennel"

function Say($text) { Write-Host "kennel: $text" }
function Fail($text) { Write-Host "kennel: $text" -ForegroundColor Red; exit 1 }
# Downloads $uri to $out and gives back the HTTP status the server answered
# with, or 0 when none answered (no network, a name that doesn't resolve), so
# a release that isn't there is told apart from a network that isn't.
function Get-Status($uri, $out) {
    try {
        Invoke-WebRequest -UseBasicParsing -Uri $uri -OutFile $out
        return 200
    } catch {
        $response = $_.Exception.Response
        if ($response) { return [int]$response.StatusCode }
        return 0
    }
}

if (-not [Environment]::Is64BitOperatingSystem) { Fail "Kennel needs 64-bit Windows." }
if (Get-Process -Name "kennel-desktop" -ErrorAction SilentlyContinue) {
    Fail "Kennel is running. Quit it first (the tray icon's menu, Quit Kennel), then run this again."
}
# A tab's console host can outlive Kennel for a moment, and it runs from
# Kennel's folder, so the old copy couldn't be moved while it does.
$console = Get-Process -Name "OpenConsole" -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -and $_.Path.StartsWith("$dir\", [StringComparison]::OrdinalIgnoreCase) }
if ($console) { Fail "a tab of Kennel's is still closing (OpenConsole.exe). Wait a moment, then run this again." }

# A run that stopped halfway can leave the old copy aside as kennel.old-*.
# If no whole copy is in its place, the newest one goes back now. None is
# deleted here: the spares go only once a new copy is in place, below.
$programs = Split-Path $dir
function Test-Whole {
    # A move that stopped partway, or a cleanup that couldn't delete a file
    # still being scanned, can leave kennel-desktop.exe alone in $dir, so a
    # whole install also has the ConPTY beside it.
    (Test-Path (Join-Path $dir "kennel-desktop.exe")) -and
        (Test-Path (Join-Path $dir "conpty.dll")) -and
        (Test-Path (Join-Path $dir "x64\OpenConsole.exe"))
}
$aside = @(Get-ChildItem -Directory -Path $programs -Filter "kennel.old-*" -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending)
if ($aside.Count -gt 0 -and -not (Test-Whole)) {
    # A folder there that isn't whole is a half-made copy from a move that
    # failed and couldn't be cleared, so it goes aside as kennel.half-*, to
    # be deleted once a new copy is in place.
    if (Test-Path $dir) {
        try {
            Rename-Item -Path $dir -NewName ("kennel.half-" + [Guid]::NewGuid())
        } catch {
            Fail "the last install stopped halfway and a file in $dir is in use: $_. Your old Kennel is at $($aside[0].FullName)."
        }
    }
    try {
        Rename-Item -Path $aside[0].FullName -NewName (Split-Path $dir -Leaf)
    } catch {
        Fail "couldn't put your old Kennel back from $($aside[0].FullName): $_. It is still there; run this again."
    }
}

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("kennel-" + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    $status = Get-Status "$base/SHA256SUMS" "$tmp\SHA256SUMS"
    if ($status -eq 404) {
        Fail "no Kennel release is published yet, so there is nothing to install ($base/SHA256SUMS isn't there). Watch $repo/releases for the first one."
    }
    if ($status -eq 0) { Fail "couldn't reach $base. Check your internet connection and run this again." }
    if ($status -ne 200) { Fail "$base answered HTTP $status for SHA256SUMS. Run this again in a few minutes." }
    $line = Get-Content "$tmp\SHA256SUMS" | Where-Object { $_ -match '^([0-9a-f]{64})  (kennel-[0-9.]+-windows-x86_64\.zip)$' } | Select-Object -First 1
    if (-not $line) { Fail "the newest release has no Windows build" }
    $null = $line -match '^([0-9a-f]{64})  (.+)$'
    $want = $Matches[1]
    $name = $Matches[2]
    Say "downloading $name"
    $status = Get-Status "$base/$name" "$tmp\$name"
    if ($status -eq 404) { Fail "the release lists $name but the file isn't published yet. Run this again in a few minutes." }
    if ($status -eq 0) { Fail "the download of $name was cut off. Check your internet connection and run this again." }
    if ($status -ne 200) { Fail "the download of $name failed: HTTP $status. Run this again in a few minutes." }
    $got = (Get-FileHash "$tmp\$name" -Algorithm SHA256).Hash.ToLower()
    if ($got -ne $want) { Fail "the download doesn't match its SHA-256 in SHA256SUMS, so nothing was installed" }
    Say "checksum ok"

    Expand-Archive -Path "$tmp\$name" -DestinationPath "$tmp\app"
    if (-not (Test-Path "$tmp\app\kennel-desktop.exe")) { Fail "the download has no kennel-desktop.exe in it" }
    # The old copy is renamed aside, not deleted, so a file in use there
    # stops the install before anything is lost, and a move that fails puts
    # it back. It is deleted only once the new copy is in its place.
    $old = Join-Path $programs ("kennel.old-" + [Guid]::NewGuid())
    if (Test-Path $dir) {
        try {
            Rename-Item -Path $dir -NewName (Split-Path $old -Leaf)
        } catch {
            Fail "couldn't move the old Kennel aside, a file in $dir is in use: $_. Nothing was deleted."
        }
    }
    New-Item -ItemType Directory -Force -Path $programs | Out-Null
    try {
        Move-Item "$tmp\app" $dir
    } catch {
        $why = $_
        # A move between drives copies, and can stop partway.
        if (Test-Path $dir) { Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue }
        if (Test-Path $old) {
            try {
                Rename-Item -Path $old -NewName (Split-Path $dir -Leaf)
            } catch {
                # The half-made copy couldn't be cleared, so the old one
                # can't go back yet; the next run of this puts it back.
                Fail "couldn't put the new Kennel in place: $why. Your old Kennel is at $old; run this again to put it back."
            }
        }
        Fail "couldn't put the new Kennel in place: $why. Your old one is untouched."
    }
    if (Test-Path $old) { Remove-Item -Recurse -Force $old -ErrorAction SilentlyContinue }
    # Old copies and half-made ones left by runs that stopped halfway go
    # too, now that a whole new copy is in place.
    Get-ChildItem -Directory -Path $programs -Filter "kennel.old-*" -ErrorAction SilentlyContinue |
        ForEach-Object { Remove-Item -Recurse -Force $_.FullName -ErrorAction SilentlyContinue }
    Get-ChildItem -Directory -Path $programs -Filter "kennel.half-*" -ErrorAction SilentlyContinue |
        ForEach-Object { Remove-Item -Recurse -Force $_.FullName -ErrorAction SilentlyContinue }
    # Files from the internet carry a mark that makes Windows ask before
    # running them; this copy was checked against its SHA-256 above.
    Get-ChildItem -Recurse -File $dir | Unblock-File

    $exe = Join-Path $dir "kennel-desktop.exe"
    # The entry is named Kennel.lnk, and was kennel.lnk before. The Start
    # menu's folder ignores case, so saving over kennel.lnk would keep that
    # name: the old one is deleted first and the new one made under its own.
    foreach ($linkName in "kennel.lnk", "Kennel.lnk") {
        $path = Join-Path (Split-Path $startMenu) $linkName
        if (Test-Path $path) { Remove-Item -Force $path }
    }
    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut($startMenu)
    $link.TargetPath = $exe
    $link.WorkingDirectory = $env:USERPROFILE
    $link.IconLocation = "$exe,0"
    $link.Description = "Every coding agent you run, in one window"
    $link.Save()
    try {
        Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class KennelLink {
    [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface IPropertyStore {
        int GetCount(out uint count);
        int GetAt(uint index, out PropertyKey key);
        int GetValue(ref PropertyKey key, out PropVariant value);
        int SetValue(ref PropertyKey key, ref PropVariant value);
        int Commit();
    }
    [StructLayout(LayoutKind.Sequential, Pack = 4)]
    struct PropertyKey { public Guid fmtid; public uint pid; }
    [StructLayout(LayoutKind.Explicit)]
    struct PropVariant { [FieldOffset(0)] public ushort vt; [FieldOffset(8)] public IntPtr p; }
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, PreserveSig = false)]
    static extern void SHGetPropertyStoreFromParsingName(string path, IntPtr bind, int flags, ref Guid iid, out IPropertyStore store);
    public static void SetAppId(string path, string id) {
        Guid iid = new Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99");
        IPropertyStore store;
        // GPS_READWRITE
        SHGetPropertyStoreFromParsingName(path, IntPtr.Zero, 2, ref iid, out store);
        PropertyKey key = new PropertyKey { fmtid = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3"), pid = 5 };
        // VT_LPWSTR
        PropVariant value = new PropVariant { vt = 31, p = Marshal.StringToCoTaskMemUni(id) };
        try {
            Marshal.ThrowExceptionForHR(store.SetValue(ref key, ref value));
            Marshal.ThrowExceptionForHR(store.Commit());
        } finally {
            Marshal.FreeCoTaskMem(value.p);
            Marshal.ReleaseComObject(store);
        }
    }
}
"@
        [KennelLink]::SetAppId($startMenu, $appId)
    } catch {
        # Only the notifications' name and icon depend on it.
        Say "couldn't set the Start menu entry's app id; notifications may show without Kennel's icon"
    }

    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $parts = if ($userPath) { $userPath.Split(";") | Where-Object { $_ } } else { @() }
    if ($parts -notcontains $dir) {
        [Environment]::SetEnvironmentVariable("Path", (($parts + $dir) -join ";"), "User")
        Say "added $dir to your PATH (new terminals will see it)"
    }

    Write-Host "Installed Kennel:"
    Write-Host "  $exe"
    Write-Host "  open it from the Start menu (search for Kennel), and pin it there or to the taskbar"
} finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
