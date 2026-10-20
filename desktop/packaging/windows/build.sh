#!/bin/sh
# Cross-builds kennel-desktop for Windows (x86_64) on Linux, for trying it on
# a Windows PC. Not a release build: see "wintest" in the root Cargo.toml.
#
#   desktop/packaging/windows/build.sh          build the .exe and stage it
#   desktop/packaging/windows/build.sh clippy   clippy for Windows with
#                                               -D warnings, no .exe
#
# Needs: rustup target add x86_64-pc-windows-msvc --toolchain 1.95.0,
# cargo install cargo-xwin, and clang, lld and llvm (for clang-cl, lld-link
# and llvm-rc). The first run downloads Microsoft's build libraries (about
# 1 GB, kept by cargo-xwin in ~/.cache/cargo-xwin).
#
# Everything it writes goes under ~/.cache/kennel-windows (or
# $KENNEL_WINDOWS_DIR), never into the repo:
#   target/          cargo's build folder, 2 to 4 GB; delete it to get the
#                    space back. Its x86_64-pc-windows-msvc/wintest/
#                    incremental/ keeps kennel's own crates quick to rebuild
#                    and grows with every rebuild; delete just that when it
#                    gets big
#   kennel-desktop/  the folder to copy to the PC: kennel-desktop.exe, the
#                    shader sources, run.bat, a README.txt, the licenses and
#                    kennel's own ConPTY (conpty.dll, x64\OpenConsole.exe)
#   conpty/          Microsoft's ConPTY package, downloaded once from NuGet
#                    and checked against its SHA-256
#
# GPUI's Windows renderer compiles its shaders when the app starts in these
# builds, reading them from the folder they had on this machine (the path is
# built into the .exe). Windows reads that path as the same folder on the
# drive kennel runs from, so run.bat copies the shipped .hlsl files there
# before starting kennel.
#
# Builds are capped at 4 GB of memory and 3 jobs (KENNEL_JOBS changes that).

set -eu

desktop=$(cd "$(dirname "$0")/../.." && pwd)
repo=$(dirname "$desktop")
target=x86_64-pc-windows-msvc
cache=${KENNEL_WINDOWS_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/kennel-windows}
jobs=${KENNEL_JOBS:-3}

mode=build
case "${1:-}" in
build | clippy)
    mode=$1
    shift
    ;;
-h | --help)
    sed -n '2,30p' "$0" | sed 's/^# \{0,1\}//'
    exit 0
    ;;
esac

need() {
    if ! command -v "$1" >/dev/null 2>&1; then
        echo "windows/build.sh: $1 not found. $2" >&2
        exit 1
    fi
}
need cargo-xwin "Install it with: cargo install cargo-xwin"
need clang-cl "Install clang."
need lld-link "Install lld."
need llvm-rc "Install llvm."
need unzip "Install unzip."
need sha256sum "Install coreutils."
if ! (cd "$desktop" && rustup target list --installed) | grep -qx "$target"; then
    echo "windows/build.sh: the $target target is missing. From desktop/: rustup target add $target" >&2
    exit 1
fi

mkdir -p "$cache"
free_kb=$(df -Pk "$cache" | awk 'NR == 2 { print $4 }')
if [ "$free_kb" -lt 5000000 ]; then
    echo "windows/build.sh: only $((free_kb / 1024)) MB free under $cache; a build needs up to 4 GB" >&2
    exit 1
fi

# llvm-rc looks for files a resource script names relative to the script, and
# the one GPUI embeds (its manifest) is preprocessed into another folder
# first, so it can't find its own files. Microsoft's rc.exe looks in the
# folder it was started from instead. This shim points llvm-rc at the crate
# being built too.
tools="$cache/tools"
mkdir -p "$tools"
llvm_rc=$(command -v llvm-rc)
# shellcheck disable=SC2016 # the shim expands these when it runs
printf '#!/bin/sh\nexec "%s" /I "${CARGO_MANIFEST_DIR:-.}" "$@"\n' "$llvm_rc" >"$tools/llvm-rc"
chmod +x "$tools/llvm-rc"
# embed-resource takes RC_<target> before RC_<target with _> and RC, and
# only then llvm-rc from PATH. Naming the shim in the first one wins over
# any of them already set here. The name has dashes, so it goes through env.
rc="RC_$target=$tools/llvm-rc"

cap=""
if command -v systemd-run >/dev/null 2>&1; then
    cap="systemd-run --user --scope -q -p MemoryMax=4G -p MemorySwapMax=0"
fi

cd "$desktop"
export CARGO_TARGET_DIR="$cache/target"
if [ "$mode" = clippy ]; then
    echo "clippy for $target ($jobs jobs)"
    # shellcheck disable=SC2086 # $cap is a command line, split on purpose
    $cap env "$rc" cargo xwin clippy --target "$target" -j "$jobs" --workspace --all-targets --keep-going "$@" -- -D warnings
    exit 0
fi

echo "building kennel-desktop for $target ($jobs jobs)"
# shellcheck disable=SC2086
$cap env "$rc" cargo xwin build --profile wintest --target "$target" -j "$jobs" -p kennel-desktop "$@"

echo "staging $cache/kennel-desktop"
out="$cache/kennel-desktop"
rm -rf "$out"
mkdir -p "$out/shaders"
cp "$CARGO_TARGET_DIR/$target/wintest/kennel-desktop.exe" "$out/"
cp "$repo/LICENSE" "$out/LICENSE.txt"
cp "$repo/THIRD_PARTY_NOTICES.txt" "$out/"
# The fonts the .exe carries are under the SIL OFL, which travels with them.
mkdir -p "$out/licenses"
cp "$desktop/assets/fonts/FunnelSans-OFL.txt" "$out/licenses/"
# The ConPTY that comes with Windows can drop escape sequences it doesn't
# know, such as claude's status reports, and older Windows has an older one.
# portable-pty uses a conpty.dll beside the .exe before the system's, and
# that conpty.dll starts the OpenConsole.exe in x64\ beside it, the layout
# Microsoft's own package uses.
conpty_version=1.25.260930003
conpty_sha256=02b07b349af66d801159bdf9e440d4a1ce78bb951f37fc8609731665afdae7ee
conpty_pkg="$cache/conpty/$conpty_version/conpty.nupkg"
if [ ! -f "$conpty_pkg" ]; then
    need curl "Install curl."
    mkdir -p "$(dirname "$conpty_pkg")"
    curl -fsSL -o "$conpty_pkg.part" \
        "https://api.nuget.org/v3-flatcontainer/microsoft.windows.console.conpty/$conpty_version/microsoft.windows.console.conpty.$conpty_version.nupkg"
    mv "$conpty_pkg.part" "$conpty_pkg"
fi
if ! printf '%s  %s\n' "$conpty_sha256" "$conpty_pkg" | sha256sum -c --status; then
    echo "windows/build.sh: $conpty_pkg doesn't match its SHA-256; delete it to download it again" >&2
    exit 1
fi
mkdir -p "$out/x64"
unzip -p "$conpty_pkg" runtimes/win-x64/native/conpty.dll >"$out/conpty.dll"
unzip -p "$conpty_pkg" build/native/runtimes/x64/OpenConsole.exe >"$out/x64/OpenConsole.exe"
cp "$desktop/packaging/windows/ConPTY-LICENSE.txt" "$out/licenses/"
# What a tester tries, with Windows line endings so Notepad shows it right.
sed 's/$/\r/' "$repo/TESTING.md" >"$out/TESTING.txt"

# The shader sources, from the gpui-pre-windows that was just built, and the
# folder the .exe will look for them in.
gpui_windows=$(cargo metadata --format-version 1 --filter-platform "$target" |
    grep -o '"manifest_path":"[^"]*/gpui-pre-windows-[0-9][^"/]*/Cargo.toml"' | head -n 1 |
    sed 's/^"manifest_path":"//; s/"$//' | xargs dirname)
cp "$gpui_windows"/src/*.hlsl "$out/shaders/"
printf '%s\n' "$gpui_windows/src" >"$out/shaders/where.txt"
windows_path=$(printf '%s' "$gpui_windows/src" | sed 's|/|\\|g')
# Windows line endings, which cmd.exe needs.
sed 's/$/\r/' >"$out/run.bat" <<EOF
@echo off
rem A test build of kennel compiles GPUI's shaders when it starts, from the
rem folder they were in on the Linux machine that built it. Windows reads
rem that path as the same folder on the current drive, so put the shipped
rem copies there first.
setlocal
cd /d "%~dp0"
set "SHADERS=%~d0$windows_path"
if not exist "%SHADERS%" mkdir "%SHADERS%"
copy /y "%~dp0shaders\\*.hlsl" "%SHADERS%\\" >nul
if errorlevel 1 (
    echo could not copy the shaders to %SHADERS%
    pause
    exit /b 1
)
start "" "%~dp0kennel-desktop.exe"
EOF
sed 's/$/\r/' >"$out/README.txt" <<EOF
This is a test build of kennel. Start it with run.bat, not by opening
kennel-desktop.exe directly.

kennel-desktop.exe compiles its shaders when it starts, from this folder on
the drive it runs from:

    $windows_path

run.bat copies the files in the shaders folder there first. Started any
other way, kennel can't draw its window.
EOF
ls -l "$out"
echo "done. copy $out to the Windows PC and double-click run.bat"
