#!/usr/bin/env bash
# Removes what install.sh put in place, on Linux or macOS:
#   curl -fsSL https://getkennel.dev/uninstall.sh | bash
# Your tabs and settings stay in Kennel's state folder, and no Claude or
# Codex session is touched.
set -euo pipefail

bin_dir=${XDG_BIN_HOME:-$HOME/.local/bin}

if [ "$(uname -s)" = Darwin ]; then
    # kennel.app is the name from before the rename to Kennel.app; on a
    # Mac's disk, which ignores case, the two are one folder.
    rm -rf "$HOME/Applications/Kennel.app" "$HOME/Applications/kennel.app"
    rm -f "$bin_dir/kennel-desktop"
    echo "Removed Kennel. Your tabs and settings are still in its state folder."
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
echo "Removed Kennel. Your tabs are still in ${XDG_STATE_HOME:-$HOME/.local/state}/kennel."
