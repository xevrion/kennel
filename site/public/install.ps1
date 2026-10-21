# kennel's installer for Windows, in PowerShell:
#   irm https://getkennel.dev/install.ps1 | iex
#
# Downloads the newest release from GitHub, checks it against the release's
# SHA256SUMS, and installs it for your user only, with no admin rights:
# kennel goes in %LOCALAPPDATA%\Programs\kennel, a Start menu entry makes it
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
$startMenu = Join-Path ([Environment]::GetFolderPath("Programs")) "kennel.lnk"
# The id kennel's notifications go by (gpui_notify::APP_ID); the shortcut
# carries it so they show kennel's name and icon.
$appId = "io.github.xevrion.kennel"

function Say($text) { Write-Host "kennel: $text" }
function Fail($text) { Write-Host "kennel: $text" -ForegroundColor Red; exit 1 }

if (-not [Environment]::Is64BitOperatingSystem) { Fail "kennel needs 64-bit Windows." }
if (Get-Process -Name "kennel-desktop" -ErrorAction SilentlyContinue) {
    Fail "kennel is running. Quit it first (the tray icon's menu, Quit kennel), then run this again."
}

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("kennel-" + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    try {
        Invoke-WebRequest -UseBasicParsing -Uri "$base/SHA256SUMS" -OutFile "$tmp\SHA256SUMS"
    } catch {
        Fail "couldn't reach $base"
    }
    $line = Get-Content "$tmp\SHA256SUMS" | Where-Object { $_ -match '^([0-9a-f]{64})  (kennel-[0-9.]+-windows-x86_64\.zip)$' } | Select-Object -First 1
    if (-not $line) { Fail "the newest release has no Windows build" }
    $null = $line -match '^([0-9a-f]{64})  (.+)$'
    $want = $Matches[1]
    $name = $Matches[2]
    Say "downloading $name"
    Invoke-WebRequest -UseBasicParsing -Uri "$base/$name" -OutFile "$tmp\$name"
    $got = (Get-FileHash "$tmp\$name" -Algorithm SHA256).Hash.ToLower()
    if ($got -ne $want) { Fail "the download doesn't match its SHA-256 in SHA256SUMS, so nothing was installed" }
    Say "checksum ok"

    Expand-Archive -Path "$tmp\$name" -DestinationPath "$tmp\app"
    if (-not (Test-Path "$tmp\app\kennel-desktop.exe")) { Fail "the download has no kennel-desktop.exe in it" }
    # The old copy goes only once the new one is unpacked and whole.
    if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
    New-Item -ItemType Directory -Force -Path (Split-Path $dir) | Out-Null
    Move-Item "$tmp\app" $dir
    # Files from the internet carry a mark that makes Windows ask before
    # running them; this copy was checked against its SHA-256 above.
    Get-ChildItem -Recurse -File $dir | Unblock-File

    $exe = Join-Path $dir "kennel-desktop.exe"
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
        Say "couldn't set the Start menu entry's app id; notifications may show without kennel's icon"
    }

    $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $parts = if ($userPath) { $userPath.Split(";") | Where-Object { $_ } } else { @() }
    if ($parts -notcontains $dir) {
        [Environment]::SetEnvironmentVariable("Path", (($parts + $dir) -join ";"), "User")
        Say "added $dir to your PATH (new terminals will see it)"
    }

    Write-Host "installed kennel:"
    Write-Host "  $exe"
    Write-Host "  open it from the Start menu (search for kennel), and pin it there or to the taskbar"
} finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
