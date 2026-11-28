#!/usr/bin/env bash
# Points the Nix package at a published release: writes its version and the
# Linux tarball's checksum into release.json, both read from that release's
# SHA256SUMS, so neither is typed by hand.
#
#   desktop/packaging/nix/update.sh SHA256SUMS
#
# Run it once the release is published: the flake on main downloads the
# tarball from the release page, so pointing it at one that isn't there yet
# breaks `nix run github:xevrion/kennel` until it is.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
sums=${1:?usage: update.sh SHA256SUMS}

# sha256sum's lines, with Windows line endings or its binary-mode "*" too.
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

printf '{\n  "version": "%s",\n  "sha256": "%s"\n}\n' "$version" "$sha256" >"$here/release.json"
echo "desktop/packaging/nix/release.json now points at $version"
