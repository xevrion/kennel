#!/usr/bin/env bash
# Points kennel-bin's PKGBUILD at a published release: pkgver and the Linux
# tarball's SHA-256, both read from that release's SHA256SUMS, so neither is
# typed by hand, then rewrites .SRCINFO. release.sh does the same for a
# release built on this machine; this is for one built by release.yml.
#
#   desktop/packaging/aur/update.sh SHA256SUMS
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
sums=${1:?usage: update.sh SHA256SUMS}
pkgbuild=$here/kennel-bin/PKGBUILD

line=$(tr -d '\r' <"$sums" | grep -E '^[0-9a-f]{64} [ *]kennel-desktop-[0-9]+\.[0-9]+\.[0-9]+-linux-x86_64\.tar\.xz$') || {
    echo "update.sh: $sums lists no kennel-desktop-X.Y.Z-linux-x86_64.tar.xz" >&2
    exit 1
}
[ "$(printf '%s\n' "$line" | wc -l)" -eq 1 ] || {
    echo "update.sh: $sums lists more than one Linux tarball" >&2
    exit 1
}
sha256=${line%% *}
version=${line#*kennel-desktop-}
version=${version%-linux-x86_64.tar.xz}

old=$(sed -n 's/^pkgver=//p' "$pkgbuild")
tmp=$pkgbuild.new
sed -e "s/^pkgver=.*/pkgver=$version/" \
    -e "s/^sha256sums_x86_64=.*/sha256sums_x86_64=('$sha256')/" "$pkgbuild" >"$tmp"
# A new version starts again at pkgrel 1; the same one keeps its pkgrel.
if [ "$old" != "$version" ]; then
    sed 's/^pkgrel=.*/pkgrel=1/' "$tmp" >"$tmp.2" && mv "$tmp.2" "$tmp"
fi
grep -qx "pkgver=$version" "$tmp" && grep -qx "sha256sums_x86_64=('$sha256')" "$tmp" || {
    rm -f "$tmp"
    echo "update.sh: $pkgbuild has no pkgver= or sha256sums_x86_64= line to set" >&2
    exit 1
}
mv "$tmp" "$pkgbuild"
"$here/srcinfo.sh" "$here/kennel-bin" >/dev/null
echo "desktop/packaging/aur/kennel-bin now points at $version"
