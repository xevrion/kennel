#!/usr/bin/env bash
# Builds a release folder and tarball to hand to friends:
#   dist/kennel-desktop-<version>-linux-x86_64.tar.gz
# They unpack it and run ./install.sh; no Rust needed on their side.
set -euo pipefail

desktop=$(cd "$(dirname "$0")/.." && pwd)
version=$(grep -m1 '^version' "$desktop/Cargo.toml" | cut -d'"' -f2)
name=kennel-desktop-$version-linux-$(uname -m)
target=${CARGO_TARGET_DIR:-$desktop/../target}
dist=$desktop/../dist

(cd "$desktop" && cargo build --profile desktop -p kennel-desktop)

rm -rf "${dist:?}/$name"
mkdir -p "$dist/$name"
install -m755 "$target/desktop/kennel-desktop" "$dist/$name/"
strip "$dist/$name/kennel-desktop" 2>/dev/null || true
install -m644 "$desktop/assets/kennel.svg" "$dist/$name/"
install -Dm644 -t "$dist/$name/icons-png" "$desktop/assets/icons-png"/kennel-*.png
install -m755 "$desktop/packaging/install.sh" "$desktop/packaging/uninstall.sh" "$dist/$name/"
install -m644 "$desktop/packaging/README.txt" "$desktop/assets/fonts/NotoColorEmoji-OFL.txt" "$dist/$name/"
tar -C "$dist" -czf "$dist/$name.tar.gz" "$name"

# The newest glibc symbol the binary needs: friends need at least this glibc.
glibc=$(objdump -T "$dist/$name/kennel-desktop" | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1)
echo "$dist/$name.tar.gz ($(du -h "$dist/$name.tar.gz" | cut -f1), needs $glibc or newer)"
