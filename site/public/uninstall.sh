#!/usr/bin/env bash
# Removes what install.sh put in place, on Linux or macOS:
#   curl -fsSL https://getkennel.dev/uninstall.sh | bash
# Your tabs and settings stay in kennel's state folder, and no Claude or
# Codex session is touched.
set -euo pipefail

bin_dir=${XDG_BIN_HOME:-$HOME/.local/bin}

if [ "$(uname -s)" = Darwin ]; then
    rm -rf "$HOME/Applications/kennel.app"
    rm -f "$bin_dir/kennel-desktop"
    echo "removed kennel. your tabs and settings are still in kennel's state folder"
    exit 0
fi

data=${XDG_DATA_HOME:-$HOME/.local/share}
rm -f "$bin_dir/kennel-desktop" \
    "$data/applications/kennel.desktop" \
    "$data/metainfo/io.github.xevrion.kennel.metainfo.xml" \
    "$data/icons/hicolor/scalable/apps/kennel.svg" \
    "$data/icons/hicolor/symbolic/apps/kennel-symbolic.svg" \
    "$data"/icons/hicolor/*x*/apps/kennel.png
if command -v update-desktop-database >/dev/null; then
    update-desktop-database -q "$data/applications" 2>/dev/null || true
fi
echo "removed kennel desktop. your tabs are still in ${XDG_STATE_HOME:-$HOME/.local/state}/kennel"
