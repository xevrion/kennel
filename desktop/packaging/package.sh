#!/usr/bin/env bash
# Builds a release folder and tarball to hand to friends:
#   dist/kennel-desktop-<version>-linux-x86_64.tar.xz
# They unpack it (tar xf) and run ./install.sh; no Rust needed on their side.
# The .rpm spec and the kennel-bin AUR package are built from this tarball
# too, so everything they install has to be in it.
#
# KENNEL_BIN=path skips the build and packs that binary instead (release.sh
# builds once and passes it). KENNEL_DIST=dir writes somewhere other than
# dist/ at the repository root.
set -euo pipefail

desktop=$(cd "$(dirname "$0")/.." && pwd)
root=$(cd "$desktop/.." && pwd)
version=$(grep -m1 '^version' "$desktop/Cargo.toml" | cut -d'"' -f2)
name=kennel-desktop-$version-linux-$(uname -m)
target=${CARGO_TARGET_DIR:-$root/target}
dist=${KENNEL_DIST:-$root/dist}

if [ -n "${KENNEL_BIN:-}" ]; then
    bin=$KENNEL_BIN
else
    (cd "$desktop" && cargo build --profile desktop -p kennel-desktop)
    bin=$target/desktop/kennel-desktop
fi

rm -rf "${dist:?}/$name"
mkdir -p "$dist/$name"
install -m755 "$bin" "$dist/$name/kennel-desktop"
strip "$dist/$name/kennel-desktop" 2>/dev/null || true
install -m644 "$desktop/assets/kennel.svg" "$desktop/assets/kennel-symbolic.svg" "$dist/$name/"
install -Dm644 -t "$dist/$name/icons-png" "$desktop/assets/icons-png"/kennel-*.png
install -m755 "$desktop/packaging/install.sh" "$desktop/packaging/uninstall.sh" "$dist/$name/"
install -m644 "$desktop/packaging/README.txt" \
    "$desktop/packaging/kennel.desktop" \
    "$desktop/packaging/io.github.xevrion.kennel.metainfo.xml" \
    "$desktop/assets/fonts/NotoColorEmoji-OFL.txt" \
    "$root/LICENSE" "$root/THIRD_PARTY_LICENSES.md" "$root/THIRD_PARTY_NOTICES.txt" \
    "$dist/$name/"
# xz, not gzip: the binary is already stripped, and xz -9 packs it into a
# quarter less (20.4 MB against 26.6 MB for 0.1.0). Every distro's tar
# unpacks it. Sorted names, root ownership and one timestamp, so the archive
# lists the same way on every machine.
rm -f "$dist/$name.tar.xz"
mtime=${SOURCE_DATE_EPOCH:-$(git -C "$root" log -1 --format=%ct 2>/dev/null || date +%s)}
tar -C "$dist" --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$mtime" \
    -cf - "$name" | xz -9 -T0 >"$dist/$name.tar.xz"

# The newest glibc symbol the binary needs: friends need at least this glibc.
glibc=$(objdump -T "$dist/$name/kennel-desktop" | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1)
echo "$dist/$name.tar.xz ($(du -h "$dist/$name.tar.xz" | cut -f1), needs $glibc or newer)"
