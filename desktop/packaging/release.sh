#!/usr/bin/env bash
# Builds everything a GitHub release carries, from one release build:
#
#   dist/kennel-desktop-<version>-linux-<arch>.tar.xz   any distro, ./install.sh
#   dist/kennel_<version>_<debarch>.deb                Debian, Ubuntu
#   dist/kennel-<version>-1.<arch>.rpm                 Fedora, openSUSE
#   dist/SHA256SUMS
#
# and points the kennel-bin AUR package at the new tarball. "Releasing" in
# CONTRIBUTING.md has the whole procedure.
#
#   desktop/packaging/release.sh               build, then package
#   desktop/packaging/release.sh --bin PATH    package a binary built already
#
# KENNEL_DIST=dir writes somewhere other than dist/. The .deb is put together
# with ar and tar, so dpkg is not needed; the .rpm needs rpmbuild.
set -euo pipefail
umask 022

packaging=$(cd "$(dirname "$0")" && pwd)
desktop=$(cd "$packaging/.." && pwd)
root=$(cd "$desktop/.." && pwd)
version=$(grep -m1 '^version' "$desktop/Cargo.toml" | cut -d'"' -f2)
arch=$(uname -m)
dist=${KENNEL_DIST:-$root/dist}
name=kennel-desktop-$version-linux-$arch
maintainer="Yash Bavadiya <krbavadiya11@gmail.com>"
summary="Named tabs for your Claude Code, Codex and shell sessions"

bin=
case "${1:-}" in
--bin)
    bin=${2:?--bin needs the path of a kennel-desktop binary}
    ;;
"") ;;
*)
    echo "usage: release.sh [--bin PATH]" >&2
    exit 2
    ;;
esac

die() {
    echo "release.sh: $*" >&2
    exit 1
}

# A release is built from a commit, never from uncommitted changes. The AUR
# folder is left out: this script rewrites kennel-bin itself, so a second run
# finds it changed. KENNEL_ALLOW_DIRTY=1 skips the check, for testing only.
if [ -z "${KENNEL_ALLOW_DIRTY:-}" ]; then
    git -C "$root" diff --quiet HEAD -- . ':(exclude)desktop/packaging/aur' ||
        die "commit or stash your changes first"
fi

# rpm and pacman both refuse a dash in the version, and a pre-release would
# need its own naming in each format; plain x.y.z only.
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "version $version is not x.y.z"
case $arch in
x86_64) deb_arch=amd64 ;;
aarch64) deb_arch=arm64 ;;
*) die "no package names for $arch" ;;
esac
for tool in ar tar xz gzip jq objdump rpmbuild sha256sum md5sum; do
    command -v "$tool" >/dev/null || die "needs $tool"
done
"$root/scripts/licenses.sh" --check ||
    die "commit the regenerated THIRD_PARTY_LICENSES.md and THIRD_PARTY_NOTICES.txt first"
# Every license the binary is shipped under, as SPDX. The .deb and .rpm take
# it from here; the PKGBUILDs carry it as a list, which has to match. namcap
# rejects FSL-1.1-MIT as an SPDX id, so the lists spell it LicenseRef-FSL-1.1-MIT.
license=$("$root/scripts/licenses.sh" --spdx)
aur_license=${license//FSL-1.1-MIT/LicenseRef-FSL-1.1-MIT}
for pkg in kennel-bin kennel-git; do
    # shellcheck disable=SC2016 # expanded by the inner bash
    listed=$(bash -c 'source "$1" && printf "%s AND " "${license[@]}"' _ \
        "$packaging/aur/$pkg/PKGBUILD")
    [ "${listed% AND }" = "$aur_license" ] ||
        die "aur/$pkg/PKGBUILD license=() should list $aur_license"
done

# One build for every package.
if [ -z "$bin" ]; then
    target=${CARGO_TARGET_DIR:-$root/target}
    (cd "$desktop" && cargo build --locked --profile desktop -p kennel-desktop)
    bin=$target/desktop/kennel-desktop
fi
[ -x "$bin" ] || die "$bin is not an executable"
built=$("$bin" --version)
[ "$built" = "kennel-desktop $version" ] ||
    die "$bin says \"$built\", expected kennel-desktop $version"

mkdir -p "$dist"
dist=$(cd "$dist" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# The tarball first: the .deb, the .rpm and kennel-bin all take their files
# from its folder, so every package installs the same bytes.
KENNEL_BIN=$bin KENNEL_DIST=$dist "$packaging/package.sh"
tree=$dist/$name
tarball=$name.tar.xz
mtime=${SOURCE_DATE_EPOCH:-$(git -C "$root" log -1 --format=%ct 2>/dev/null || date +%s)}
glibc=$(objdump -T "$tree/kennel-desktop" | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1)
glibc=${glibc#GLIBC_}

# .deb ------------------------------------------------------------------------
deb=kennel_${version}_$deb_arch.deb
stage=$work/deb/root
install -Dm755 "$tree/kennel-desktop" "$stage/usr/bin/kennel-desktop"
install -Dm644 "$tree/kennel.desktop" "$stage/usr/share/applications/kennel.desktop"
install -Dm644 "$tree/io.github.xevrion.kennel.metainfo.xml" \
    "$stage/usr/share/metainfo/io.github.xevrion.kennel.metainfo.xml"
install -Dm644 "$tree/kennel.svg" "$stage/usr/share/icons/hicolor/scalable/apps/kennel.svg"
install -Dm644 "$tree/kennel-symbolic.svg" \
    "$stage/usr/share/icons/hicolor/symbolic/apps/kennel-symbolic.svg"
for png in "$tree"/icons-png/kennel-*.png; do
    size=$(basename "$png" .png)
    size=${size#kennel-}
    install -Dm644 "$png" "$stage/usr/share/icons/hicolor/${size}x${size}/apps/kennel.png"
done
doc=$stage/usr/share/doc/kennel
install -d "$doc"
for file in THIRD_PARTY_LICENSES.md THIRD_PARTY_NOTICES.txt; do
    gzip -9n <"$tree/$file" >"$doc/$file.gz"
    chmod 644 "$doc/$file.gz"
done
# Debian wants every license in one machine-readable copyright file, with
# each license text indented by a space and blank lines written as " .".
indent() { sed 's/^$/./; s/^/ /' "$1"; }
{
    echo "Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/"
    echo "Upstream-Name: kennel"
    echo "Upstream-Contact: https://github.com/xevrion/kennel/issues"
    echo "Source: https://github.com/xevrion/kennel"
    echo "Comment: kennel-desktop also contains the Rust crates listed, with"
    echo " their licenses, in /usr/share/doc/kennel/THIRD_PARTY_LICENSES.md.gz."
    echo " Their license texts and copyright notices are in"
    echo " /usr/share/doc/kennel/THIRD_PARTY_NOTICES.txt.gz."
    echo
    echo "Files: *"
    echo "Copyright: $(sed -n 's/^Copyright (c) //p' "$tree/LICENSE")"
    echo "License: MIT"
    indent "$tree/LICENSE"
    echo "Comment: Kennel's own code is MIT. The kennel-desktop binary, which"
    echo " also contains the crates and the font, is distributed under"
    echo " $license."
    echo
    echo "Files: desktop/assets/fonts/*"
    echo "Copyright: $(grep -m1 '^Copyright' "$tree/NotoColorEmoji-OFL.txt" | sed 's/^Copyright //')"
    echo "Comment: Noto Color Emoji, modified and built into kennel-desktop"
    echo "License: OFL-1.1"
    indent "$tree/NotoColorEmoji-OFL.txt"
} >"$doc/copyright"
chmod 644 "$doc/copyright"

control=$work/deb/control
mkdir -p "$control"
size_kb=$(du -sk --apparent-size "$stage" | cut -f1)
# Linked: libc, libgcc, xcb, xkbcommon. Opened with dlopen, so no tool would
# find them: Vulkan and Wayland. A Vulkan driver is what draws the window.
cat >"$control/control" <<EOF
Package: kennel
Version: $version
Architecture: $deb_arch
Maintainer: $maintainer
Installed-Size: $size_kb
Depends: libc6 (>= $glibc), libgcc-s1, libxcb1, libxkbcommon0, libxkbcommon-x11-0, libvulkan1, libwayland-client0
Recommends: mesa-vulkan-drivers | vulkan-icd, fonts-jetbrains-mono
Section: devel
Priority: optional
Homepage: https://github.com/xevrion/kennel
Description: $summary
 Kennel keeps every coding agent you run in one window, as a sidebar of
 named tabs. Each tab runs the real Claude Code, Codex CLI, your shell or
 another agent CLI, and comes back after a restart in the same session,
 resumed by its exact session id. Native, built with Rust and GPUI; it
 opens no network connections of its own.
EOF
(cd "$stage" && find usr -type f | LC_ALL=C sort | xargs md5sum) >"$control/md5sums"
chmod 644 "$control/control" "$control/md5sums"

deterministic=(--sort=name --owner=0 --group=0 --numeric-owner --mtime="@$mtime")
tar -C "$control" "${deterministic[@]}" -cf - ./control ./md5sums | xz -9 >"$work/deb/control.tar.xz"
tar -C "$stage" "${deterministic[@]}" -cf - . | xz -9 -T0 >"$work/deb/data.tar.xz"
echo "2.0" >"$work/deb/debian-binary"
rm -f "$dist/$deb"
# A .deb is an ar archive of exactly these three members, in this order.
(cd "$work/deb" && ar rcD "$dist/$deb" debian-binary control.tar.xz data.tar.xz)

# .rpm ------------------------------------------------------------------------
# No %{dist} tag: one .rpm serves every rpm distro, not only the one that
# built it. Like the tarball and .deb, it records the commit's time for the
# build and every file, and no machine name, so rebuilding the same commit
# with the same rpm gives the same .rpm.
SOURCE_DATE_EPOCH=$mtime rpmbuild -bb --quiet \
    --define "use_source_date_epoch_as_buildtime 1" \
    --define "clamp_mtime_to_source_date_epoch 1" \
    --define "_buildhost kennel" \
    --define "_topdir $work/rpmbuild" \
    --define "_sourcedir $dist" \
    --define "kennel_version $version" \
    --define "kennel_license $license" \
    --define "dist %{nil}" \
    --define "source_date_epoch_from_changelog 0" \
    "$packaging/rpm/kennel.spec"
rpm=kennel-$version-1.$arch.rpm
cp "$work/rpmbuild/RPMS/$arch/$rpm" "$dist/$rpm"

# AUR -------------------------------------------------------------------------
if [ "$arch" = x86_64 ]; then
    pkgbuild=$packaging/aur/kennel-bin/PKGBUILD
    sum=$(sha256sum "$dist/$tarball" | cut -d' ' -f1)
    old=$(sed -n 's/^pkgver=//p' "$pkgbuild")
    sed -i -e "s/^pkgver=.*/pkgver=$version/" \
        -e "s/^sha256sums_x86_64=.*/sha256sums_x86_64=('$sum')/" "$pkgbuild"
    [ "$old" = "$version" ] || sed -i 's/^pkgrel=.*/pkgrel=1/' "$pkgbuild"
    "$packaging/aur/srcinfo.sh" "$packaging/aur/kennel-bin" >/dev/null
fi

# Checksums, and only what goes on the release page left in dist/.
rm -rf "${tree:?}"
(cd "$dist" && sha256sum "$tarball" "$deb" "$rpm" >SHA256SUMS)

echo
echo "release $version, needs glibc $glibc or newer:"
for file in "$tarball" "$deb" "$rpm" SHA256SUMS; do
    printf '  %-48s %s\n' "$dist/$file" "$(du -h "$dist/$file" | cut -f1)"
done
if [ "$arch" = x86_64 ]; then
    echo "  desktop/packaging/aur/kennel-bin now points at $tarball; commit it"
fi
