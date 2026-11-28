#!/usr/bin/env bash
# Builds kennel-<version>-linux-x86_64.AppImage from a release's Linux
# tarball, so the AppImage carries the same binary the .deb, the .rpm and the
# tarball do:
#
#   desktop/packaging/appimage/build.sh dist/kennel-desktop-0.1.0-linux-x86_64.tar.xz [OUT_DIR]
#
# OUT_DIR defaults to the tarball's folder. Runs on Linux x86_64 and needs no
# FUSE: appimagetool runs extracted. It and the AppImage runtime come from the
# AppImage project's GitHub releases, pinned to the checksums below, and are
# kept in ~/.cache/kennel-appimage.
#
# The AppImage holds kennel's binary, its desktop entry, icons and AppStream
# file, and nothing else. kennel draws with Vulkan through the computer's own
# GPU driver and loader, which an AppImage must not carry, and links only
# libxcb and libxkbcommon besides glibc (2.35 or newer), which every desktop
# has; the .deb's Depends line lists the same.
set -euo pipefail
umask 022

here=$(cd "$(dirname "$0")" && pwd)

tool_version=1.9.1
tool_sha256=ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
runtime_version=20251108
runtime_sha256=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d

die() {
    echo "appimage/build.sh: $*" >&2
    exit 1
}

tarball=${1:?usage: build.sh kennel-desktop-X.Y.Z-linux-x86_64.tar.xz [OUT_DIR]}
[ -f "$tarball" ] || die "$tarball isn't a file"
name=$(basename "$tarball" .tar.xz)
[[ $name =~ ^kennel-desktop-([0-9]+\.[0-9]+\.[0-9]+)-linux-x86_64$ ]] ||
    die "$tarball isn't named kennel-desktop-X.Y.Z-linux-x86_64.tar.xz"
version=${BASH_REMATCH[1]}
out=${2:-$(dirname "$tarball")}
mkdir -p "$out"
out=$(cd "$out" && pwd)
appimage=$out/kennel-$version-linux-x86_64.AppImage

[ "$(uname -s)-$(uname -m)" = Linux-x86_64 ] || die "runs on Linux x86_64 only"
for tool in curl sha256sum tar xz; do
    command -v "$tool" >/dev/null || die "needs $tool"
done

# fetch URL FILE SHA256: downloads once, and checks the copy every time.
cache=${XDG_CACHE_HOME:-$HOME/.cache}/kennel-appimage
mkdir -p "$cache"
fetch() {
    local url=$1 file=$cache/$2 want=$3
    if [ ! -f "$file" ]; then
        curl -fsSL --retry 3 -o "$file.part" "$url"
        mv "$file.part" "$file"
    fi
    local got
    got=$(sha256sum "$file" | cut -d' ' -f1)
    if [ "$got" != "$want" ]; then
        rm -f "$file"
        die "$2 from $url is $got, expected $want"
    fi
}
tool=appimagetool-$tool_version-x86_64.AppImage
runtime=runtime-$runtime_version-x86_64
fetch "https://github.com/AppImage/appimagetool/releases/download/$tool_version/appimagetool-x86_64.AppImage" \
    "$tool" "$tool_sha256"
fetch "https://github.com/AppImage/type2-runtime/releases/download/$runtime_version/runtime-x86_64" \
    "$runtime" "$runtime_sha256"
chmod +x "$cache/$tool"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tar -C "$work" -xJf "$tarball"
tree=$work/$name
[ -x "$tree/kennel-desktop" ] || die "$tarball has no $name/kennel-desktop"

# The AppDir: kennel's files where a system install puts them under /usr,
# plus the desktop entry, icon and AppRun at the top that the format wants.
app=$work/AppDir
install -Dm755 "$tree/kennel-desktop" "$app/usr/bin/kennel-desktop"
install -Dm644 "$tree/kennel.desktop" "$app/usr/share/applications/kennel.desktop"
install -Dm644 "$tree/io.github.xevrion.kennel.metainfo.xml" \
    "$app/usr/share/metainfo/io.github.xevrion.kennel.metainfo.xml"
install -Dm644 "$tree/kennel.svg" "$app/usr/share/icons/hicolor/scalable/apps/kennel.svg"
install -Dm644 "$tree/kennel-symbolic.svg" \
    "$app/usr/share/icons/hicolor/symbolic/apps/kennel-symbolic.svg"
for png in "$tree"/icons-png/kennel-*.png; do
    size=$(basename "$png" .png)
    size=${size#kennel-}
    install -Dm644 "$png" "$app/usr/share/icons/hicolor/${size}x${size}/apps/kennel.png"
done
install -Dm644 -t "$app/usr/share/doc/kennel" "$tree/LICENSE" "$tree/THIRD_PARTY_LICENSES.md" \
    "$tree/THIRD_PARTY_NOTICES.txt" "$tree/NotoColorEmoji-OFL.txt"
cp "$tree/kennel.desktop" "$app/kennel.desktop"
echo "X-AppImage-Version=$version" >>"$app/kennel.desktop"
cp "$tree/icons-png/kennel-256.png" "$app/kennel.png"
ln -s kennel.png "$app/.DirIcon"
install -m755 "$here/AppRun" "$app/AppRun"

rm -f "$appimage"
# APPIMAGE_EXTRACT_AND_RUN lets appimagetool run where FUSE isn't there, as
# on CI runners and in containers. --no-appstream: appimagetool looks for the
# AppStream file under the desktop entry's name (kennel.appdata.xml), and the
# file is checked with appstreamcli on its own, as its header says. No update
# information is embedded: kennel's own update check, when it comes, covers
# direct downloads.
APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 VERSION=$version \
    "$cache/$tool" --no-appstream --runtime-file "$cache/$runtime" "$app" "$appimage" >&2
chmod 755 "$appimage"

built=$("$appimage" --appimage-extract-and-run --version)
[ "$built" = "kennel-desktop $version" ] ||
    die "$appimage says \"$built\", expected kennel-desktop $version"
echo "$appimage ($(du -h "$appimage" | cut -f1))"
