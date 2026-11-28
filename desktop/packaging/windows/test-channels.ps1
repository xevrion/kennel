# Installs kennel through Scoop and through winget from the manifests in
# desktop/packaging/scoop and desktop/packaging/winget, checks each install
# works, and uninstalls it again. For a throwaway Windows machine such as a CI
# runner: it installs Scoop and winget if they are missing and turns on
# winget's local manifests, which needs an administrator.
#
#   pwsh desktop/packaging/windows/test-channels.ps1
#       against the published release the manifests name, and checks Scoop's
#       checkver and autoupdate find that same release
#   pwsh desktop/packaging/windows/test-channels.ps1 -BaseUrl http://127.0.0.1:8765
#       against release files served from another folder, for a build that
#       isn't published yet. Run desktop/packaging/windows/channels.sh on
#       those files' SHA256SUMS first, so the manifests carry their hash.
#   pwsh desktop/packaging/windows/test-channels.ps1 -Live
#       through the public bucket and winget's own source, with the commands
#       the README prints, rather than the manifests in this repository. A
#       package winget's source doesn't have yet is reported as not yet
#       published, not as a failure.
#   -Version X.Y.Z checks the installed kennel says that version, rather than
#       the one in the Scoop manifest here.
param(
    [string]$BaseUrl = "",
    [string]$Version = "",
    [switch]$Live,
    [switch]$SkipScoop,
    [switch]$SkipWinget
)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$packaging = Split-Path $PSScriptRoot
$scoopManifest = Join-Path $packaging "scoop\bucket\kennel.json"
$version = if ($Version) { $Version } else { (Get-Content -Raw $scoopManifest | ConvertFrom-Json).version }
$wingetDir = Join-Path $packaging "winget\manifests\x\Xevrion\Kennel\$version"
$github = "https://github.com/xevrion/kennel/releases/download/v$version"
$work = Join-Path ([IO.Path]::GetTempPath()) ("kennel-channels-" + [Guid]::NewGuid())
New-Item -ItemType Directory -Path $work | Out-Null

function Say($text) { Write-Host "test-channels: $text" }
function Fail($text) { throw "test-channels: $text" }
# Native programs report failure by exit code, which Stop doesn't catch.
function Run($what) {
    # Splatted from a variable, so a PowerShell script such as scoop's gets
    # each argument on its own rather than all of them as one.
    $rest = @($what | Select-Object -Skip 1)
    & $what[0] @rest
    if ($LASTEXITCODE -ne 0) { Fail "$($what -join ' ') exited with $LASTEXITCODE" }
}
# Installers change PATH in the registry; this shell only sees it when told.
function Update-Path {
    $env:Path = [Environment]::GetEnvironmentVariable("Path", "Machine") + ";" +
        [Environment]::GetEnvironmentVariable("Path", "User")
}
# The folder kennel-desktop.exe is in must hold kennel's own ConPTY too.
function Test-Folder($dir) {
    foreach ($file in "kennel-desktop.exe", "conpty.dll", "x64\OpenConsole.exe") {
        if (-not (Test-Path (Join-Path $dir $file))) { Fail "$dir has no $file" }
    }
}
function Test-Version($exe) {
    # Into a file, which kennel-desktop.exe, a GUI program, writes to as it
    # is, rather than to a console it would have to borrow.
    $file = Join-Path $work ("version-" + [Guid]::NewGuid() + ".txt")
    $run = Start-Process -FilePath $exe -ArgumentList "--version" -NoNewWindow -Wait -PassThru -RedirectStandardOutput $file
    if ($run.ExitCode -ne 0) { Fail "$exe --version exited with $($run.ExitCode)" }
    $out = "$(Get-Content -Raw $file)".Trim()
    if ($out -ne "kennel-desktop $version") { Fail "$exe --version said '$out', not 'kennel-desktop $version'" }
    Say "$exe --version: $out"
}
# A copy of a manifest with the download folder pointed at $BaseUrl.
function Copy-Manifest($from, $to) {
    $text = Get-Content -Raw $from
    if ($BaseUrl) { $text = $text.Replace("$github/", "$($BaseUrl.TrimEnd('/'))/") }
    Set-Content -NoNewline -Path $to -Value $text
}

Say "kennel $version"
if (Get-Process -Name "kennel-desktop" -ErrorAction SilentlyContinue) { Fail "kennel is running; this needs a machine without it" }

try {
    if (-not $SkipScoop) {
        Say "scoop"
        if (-not (Get-Command scoop -ErrorAction SilentlyContinue)) {
            # Scoop's installer refuses an administrator unless told; CI runs as one.
            Invoke-RestMethod https://get.scoop.sh -OutFile "$work\get-scoop.ps1"
            & "$work\get-scoop.ps1" -RunAsAdmin
            Update-Path
        }
        if ($Live) {
            Run @("scoop", "bucket", "add", "xevrion", "https://github.com/xevrion/scoop-bucket")
            Run @("scoop", "install", "xevrion/kennel")
        } else {
            $bucket = Join-Path $work "bucket"
            New-Item -ItemType Directory -Path $bucket | Out-Null
            Copy-Manifest $scoopManifest "$bucket\kennel.json"
            Run @("scoop", "install", "$bucket\kennel.json")
        }

        $prefix = (scoop prefix kennel).Trim()
        Test-Folder $prefix
        $scoopRoot = if ($env:SCOOP) { $env:SCOOP } else { Join-Path $env:USERPROFILE "scoop" }
        $shim = Join-Path $scoopRoot "shims\kennel-desktop.exe"
        if (-not (Test-Path $shim)) { Fail "no shim at $shim" }
        Test-Version $shim
        $lnk = Join-Path ([Environment]::GetFolderPath("Programs")) "Scoop Apps\kennel.lnk"
        if (-not (Test-Path $lnk)) { Fail "no Start menu entry at $lnk" }
        $link = (New-Object -ComObject WScript.Shell).CreateShortcut($lnk)
        if ((Split-Path -Leaf $link.TargetPath) -ne "kennel-desktop.exe") { Fail "the Start menu entry starts $($link.TargetPath)" }
        if ($link.WorkingDirectory -ne $env:USERPROFILE) { Fail "the Start menu entry starts in $($link.WorkingDirectory), not $env:USERPROFILE" }
        Say "Start menu entry: ok"

        if (-not $BaseUrl -and -not $Live) {
            # checkver with -Update rewrites a copy of the manifest from the
            # newest GitHub release, as the bucket's updates will; it has to
            # come out the same as the one in the repository.
            $auto = Join-Path $work "auto"
            New-Item -ItemType Directory -Path $auto | Out-Null
            $fresh = Get-Content -Raw $scoopManifest | ConvertFrom-Json
            # Stale values, not empty ones: autoupdate only rewrites a field
            # the manifest has.
            $fresh.version = "0.0.0"
            $fresh.architecture."64bit".url = "https://github.com/xevrion/kennel/releases/download/v0.0.0/kennel-0.0.0-windows-x86_64.zip"
            $fresh.architecture."64bit".hash = "0" * 64
            $fresh | ConvertTo-Json -Depth 10 | Set-Content "$auto\kennel.json"
            # Called by name, not through Run: an array splatted into a
            # script passes "-App" as a value, not as the parameter's name.
            & "$scoopRoot\apps\scoop\current\bin\checkver.ps1" -App kennel -Dir $auto -Update -Force
            $want = Get-Content -Raw $scoopManifest | ConvertFrom-Json
            $got = Get-Content -Raw "$auto\kennel.json" | ConvertFrom-Json
            if ($got.version -ne $want.version) { Fail "autoupdate wrote version $($got.version), the repository has $($want.version)" }
            foreach ($field in "url", "hash") {
                $g = $got.architecture."64bit".$field
                $w = $want.architecture."64bit".$field
                if ($g -ne $w) { Fail "autoupdate wrote $field $g, the repository has $w" }
            }
            Say "checkver and autoupdate: ok"
        }

        Run @("scoop", "uninstall", "kennel")
        if (Test-Path $prefix) { Fail "scoop uninstall left $prefix" }
        if (Test-Path $lnk) { Fail "scoop uninstall left $lnk" }
        Say "scoop: ok"
    }

    if (-not $SkipWinget) {
        Say "winget"
        if (-not (Get-Command winget -ErrorAction SilentlyContinue)) {
            Install-Module -Name Microsoft.WinGet.Client -Force -Scope CurrentUser -Repository PSGallery
            Repair-WinGetPackageManager -AllUsers -Latest -Force
            Update-Path
        }
        Run @("winget", "--version")
        $published = $true
        if ($Live) {
            winget show --id Xevrion.Kennel -e --accept-source-agreements
            if ($LASTEXITCODE -ne 0) {
                $published = $false
                $note = "winget: Xevrion.Kennel is not yet published in winget's source, so nothing was installed"
                Say $note
                if ($env:GITHUB_ACTIONS) { Write-Host "::warning::$note" }
                if ($env:GITHUB_STEP_SUMMARY) { Add-Content $env:GITHUB_STEP_SUMMARY "**Not yet published.** $note." }
            }
        }
    }
    if (-not $SkipWinget -and $published) {
        if ($Live) {
            Run @("winget", "install", "--id", "Xevrion.Kennel", "-e", "--accept-package-agreements",
                "--accept-source-agreements", "--disable-interactivity")
        } else {
            $manifests = Join-Path $work "winget"
            New-Item -ItemType Directory -Path $manifests | Out-Null
            Get-ChildItem $wingetDir -Filter *.yaml | ForEach-Object { Copy-Manifest $_.FullName (Join-Path $manifests $_.Name) }
            Run @("winget", "validate", "--manifest", $manifests)
            Run @("winget", "settings", "--enable", "LocalManifestFiles")
            Run @("winget", "install", "--manifest", $manifests, "--accept-package-agreements",
                "--accept-source-agreements", "--disable-interactivity")
        }

        Update-Path
        $cmd = Get-Command kennel-desktop -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
        if (-not $cmd) { Fail "winget install left no kennel-desktop on PATH" }
        $item = Get-Item $cmd.Source
        # A link in another folder would start kennel without its ConPTY.
        if ($item.LinkType) { Fail "kennel-desktop on PATH is a $($item.LinkType) ($($cmd.Source)), not the unpacked exe" }
        $installed = Split-Path $cmd.Source
        Test-Folder $installed
        Test-Version $cmd.Source

        if ($Live) {
            Run @("winget", "uninstall", "--id", "Xevrion.Kennel", "-e", "--accept-source-agreements", "--disable-interactivity")
        } else {
            Run @("winget", "uninstall", "--manifest", $manifests, "--accept-source-agreements", "--disable-interactivity")
        }
        Update-Path
        if (Test-Path (Join-Path $installed "kennel-desktop.exe")) { Fail "winget uninstall left $installed" }
        if (Get-Command kennel-desktop -CommandType Application -ErrorAction SilentlyContinue) { Fail "winget uninstall left kennel-desktop on PATH" }
        Say "winget: ok"
    }
} finally {
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}
Say "all ok"
# A winget show that found nothing leaves its exit code behind, and a CI
# shell exits with the last one.
exit 0
