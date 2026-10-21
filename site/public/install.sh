#!/bin/sh
# kennel's installer: curl -fsSL https://getkennel.dev/install.sh | sh
#
# Downloads the newest release for this computer from GitHub, checks it
# against the release's SHA256SUMS, and runs the install.sh inside it: the
# app, its icon and an app menu entry, for your user only. No sudo, and
# nothing outside your home folder. The source of this script is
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

case $(uname -s) in
Linux) ;;
Darwin) die "macOS is still in testing, so there's no build to install yet. Follow along at $repo" ;;
*) die "this installer is for Linux. Windows is in testing: the test build is on $repo/releases" ;;
esac
arch=$(uname -m)
[ "$arch" = x86_64 ] || die "there's no build for $arch yet, only x86_64. You can build from source: $repo#run-locally"

for tool in tar xz sha256sum mktemp; do
    command -v "$tool" >/dev/null 2>&1 || die "needs $tool"
done
if command -v curl >/dev/null 2>&1; then
    fetch() { curl -fsSL --retry 3 -o "$2" "$1"; }
elif command -v wget >/dev/null 2>&1; then
    fetch() { wget -q -O "$2" "$1"; }
else
    die "needs curl or wget"
fi

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM

fetch "$base/SHA256SUMS" "$tmp/SHA256SUMS" || die "couldn't reach $base"
name=$(grep -o "kennel-desktop-[0-9][0-9.]*-linux-$arch\.tar\.xz" "$tmp/SHA256SUMS" | head -n 1)
[ -n "$name" ] || die "the newest release has no build for linux-$arch"
say "downloading $name"
fetch "$base/$name" "$tmp/$name" || die "the download failed"
(cd "$tmp" && grep "  $name\$" SHA256SUMS | sha256sum -c --status -) ||
    die "the download doesn't match its SHA-256 in SHA256SUMS, so nothing was installed"
say "checksum ok"

tar -xJf "$tmp/$name" -C "$tmp"
"$tmp/${name%.tar.xz}/install.sh"
