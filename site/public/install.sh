#!/bin/sh
# kennel's installer for Linux and macOS:
#   curl -fsSL https://getkennel.dev/install.sh | sh
# (Windows: irm https://getkennel.dev/install.ps1 | iex)
#
# Downloads the newest release for this computer from GitHub, checks it
# against the release's SHA256SUMS, and installs it for your user only. No
# sudo, and nothing outside your home folder:
# - Linux: the app, its icon and an app menu entry (the install.sh inside the
#   release), so it shows up in your launcher's search and can be pinned.
# - macOS: kennel.app in ~/Applications, where Spotlight and Launchpad find
#   it, and `kennel-desktop` in ~/.local/bin for the command line.
# Running it again installs the newest version over the old one; your tabs
# and settings stay where they are. The source of this script is
# site/public/install.sh in the repository.
set -eu

repo=https://github.com/xevrion/kennel
# KENNEL_RELEASE_URL points at another folder of release files, for testing.
base=${KENNEL_RELEASE_URL:-$repo/releases/latest/download}

say() { printf 'kennel: %s\n' "$*"; }
die() {
    printf 'kennel: %s\n' "$*" >&2
    exit 1
}

arch=$(uname -m)
case $(uname -s) in
Linux)
    os=linux
    [ "$arch" = x86_64 ] || die "there's no Linux build for $arch yet, only x86_64. You can build from source: $repo#run-locally"
    pattern="kennel-desktop-[0-9][0-9.]*-linux-$arch\.tar\.xz"
    ;;
Darwin)
    os=macos
    pattern="kennel-[0-9][0-9.]*-macos-universal\.zip"
    ;;
*) die "this installer is for Linux and macOS. On Windows, in PowerShell: irm https://getkennel.dev/install.ps1 | iex" ;;
esac

# fetch URL FILE sets $code to the HTTP status the server last answered
# with, or 000 when none answered (no network, a name that doesn't resolve),
# so a release that isn't there is told apart from a network that isn't.
if command -v curl >/dev/null 2>&1; then
    fetch() { code=$(curl -sSL --retry 3 -w '%{http_code}' -o "$2" "$1") || code=000; }
elif command -v wget >/dev/null 2>&1; then
    fetch() {
        code=$(wget -q -S -O "$2" "$1" 2>&1 | sed -n 's/^ *HTTP\/[0-9.]* \([0-9][0-9]*\).*/\1/p' | tail -n 1)
        [ -n "$code" ] || code=000
    }
else
    die "needs curl or wget"
fi
if command -v sha256sum >/dev/null 2>&1; then
    sha() { sha256sum "$1" | cut -d' ' -f1; }
elif command -v shasum >/dev/null 2>&1; then
    sha() { shasum -a 256 "$1" | cut -d' ' -f1; }
else
    die "needs sha256sum or shasum"
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM

fetch "$base/SHA256SUMS" "$tmp/SHA256SUMS"
case $code in
2??) ;;
404) die "no kennel release is published yet, so there is nothing to install ($base/SHA256SUMS isn't there). Watch $repo/releases for the first one, or build from source: $repo#run-locally" ;;
000) die "couldn't reach $base. Check your internet connection and run this again" ;;
*) die "$base answered HTTP $code for SHA256SUMS. Run this again in a few minutes" ;;
esac
name=$(grep -o "$pattern" "$tmp/SHA256SUMS" | head -n 1)
[ -n "$name" ] || die "the newest release has no build for $os ($arch)"
want=$(grep "  $name\$" "$tmp/SHA256SUMS" | cut -d' ' -f1)
say "downloading $name"
fetch "$base/$name" "$tmp/$name"
case $code in
2??) ;;
404) die "the release lists $name but the file isn't published yet. Run this again in a few minutes" ;;
000) die "the download of $name was cut off. Check your internet connection and run this again" ;;
*) die "the download of $name failed: HTTP $code. Run this again in a few minutes" ;;
esac
[ "$(sha "$tmp/$name")" = "$want" ] ||
    die "the download doesn't match its SHA-256 in SHA256SUMS, so nothing was installed"
say "checksum ok"

if [ "$os" = linux ]; then
    command -v xz >/dev/null 2>&1 || die "needs xz to unpack the download"
    tar -xJf "$tmp/$name" -C "$tmp"
    "$tmp/${name%.tar.xz}/install.sh"
    exit 0
fi

apps=$HOME/Applications
bin_dir=$HOME/.local/bin
mkdir -p "$apps" "$bin_dir" "$tmp/app"
ditto -x -k "$tmp/$name" "$tmp/app"
[ -d "$tmp/app/kennel.app" ] || die "the download has no kennel.app in it"
# The old copy goes only once the new one is unpacked and whole.
rm -rf "$apps/kennel.app"
mv "$tmp/app/kennel.app" "$apps/kennel.app"
ln -sf "$apps/kennel.app/Contents/MacOS/kennel-desktop" "$bin_dir/kennel-desktop"
echo "installed kennel:"
echo "  $apps/kennel.app (open it from Spotlight or Launchpad, or drag it to the Dock)"
echo "  $bin_dir/kennel-desktop"
case ":$PATH:" in
*":$bin_dir:"*) ;;
*) echo "  ($bin_dir is not on your PATH, so open the app from Spotlight)" ;;
esac
echo "  if kennel was open, quit it (cmd+q) and open it again to use the new version"
