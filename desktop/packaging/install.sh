#!/usr/bin/env bash
# Installs kennel desktop for the current user: the app, its icon and an app
# menu entry. Nothing outside your home folder is touched and no sudo is
# needed. Run it from a release folder (it holds kennel-desktop) or from the
# kennel repository (it builds the app first, which needs Rust).
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
bin_dir=${XDG_BIN_HOME:-$HOME/.local/bin}
data=${XDG_DATA_HOME:-$HOME/.local/share}
icons=$data/icons/hicolor

if [ -x "$here/kennel-desktop" ]; then
    bin=$here/kennel-desktop
    icon=$here/kennel.svg
    symbolic=$here/kennel-symbolic.svg
    pngs=$here/icons-png
else
    desktop=$(cd "$here/.." && pwd)
    if ! command -v cargo >/dev/null; then
        echo "kennel needs Rust to build: https://rustup.rs" >&2
        exit 1
    fi
    echo "building kennel desktop (a few minutes the first time)..."
    (cd "$desktop" && cargo build --profile desktop -p kennel-desktop)
    target=${CARGO_TARGET_DIR:-$desktop/../target}
    bin=$target/desktop/kennel-desktop
    icon=$desktop/assets/kennel.svg
    symbolic=$desktop/assets/kennel-symbolic.svg
    pngs=$desktop/assets/icons-png
fi

install -Dm755 "$bin" "$bin_dir/kennel-desktop"
# The icon goes straight into the user's hicolor folder. Never through
# xdg-icon-resource: it writes a minimal index.theme there, which shadows the
# system one and has crashed GTK apps.
install -Dm644 "$icon" "$icons/scalable/apps/kennel.svg"
# The one-color version, for trays and panels that ask for kennel-symbolic.
install -Dm644 "$symbolic" "$icons/symbolic/apps/kennel-symbolic.svg"
# PNGs too: some launchers (Qt ones without the SVG plugin, docks) show a
# missing-icon square for an SVG-only app.
for png in "$pngs"/kennel-*.png; do
    size=$(basename "$png" .png)
    size=${size#kennel-}
    install -Dm644 "$png" "$icons/${size}x${size}/apps/kennel.png"
done
if [ -f "$icons/index.theme" ] && command -v gtk-update-icon-cache >/dev/null; then
    gtk-update-icon-cache -q -t "$icons" 2>/dev/null || true
fi

# The same entry the .deb, .rpm and AUR packages install, with full paths for
# Exec and Icon: launchers often don't have ~/.local/bin on PATH, and a shell
# that read the icon theme before kennel was installed (Qt ones like Noctalia
# keep it from startup) can't find a new icon by name. The file keeps the
# name kennel.desktop, which matches the window's app_id.
mkdir -p "$data/applications"
sed -e "s|^Exec=.*|Exec=$bin_dir/kennel-desktop|" \
    -e "s|^Icon=.*|Icon=$icons/256x256/apps/kennel.png|" \
    "$here/kennel.desktop" >"$data/applications/kennel.desktop"
# AppStream metadata, so software centers can show what kennel is.
install -Dm644 "$here/io.github.xevrion.kennel.metainfo.xml" \
    "$data/metainfo/io.github.xevrion.kennel.metainfo.xml"
if command -v update-desktop-database >/dev/null; then
    update-desktop-database -q "$data/applications" 2>/dev/null || true
fi

echo "installed kennel desktop:"
echo "  $bin_dir/kennel-desktop"
echo "  open it from your app menu, or run kennel-desktop"
case ":$PATH:" in
*":$bin_dir:"*) ;;
*) echo "  ($bin_dir is not on your PATH, so the menu is the easy way)" ;;
esac
