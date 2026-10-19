#!/bin/sh
# Builds kennel on a Mac and wraps it as kennel.app, for testing. Run it on
# the Mac itself, from a clone of the repository:
#
#   desktop/packaging/macos/build.sh          build dist/macos/kennel.app
#   desktop/packaging/macos/build.sh --open   build it, then open it
#
# Needs Apple's command line tools (xcode-select --install) and Rust
# (rustup; desktop/rust-toolchain.toml picks the version). Full Xcode is not
# needed: the `mac-test` feature has GPUI compile its Metal shaders when the
# app starts instead of with Xcode's Metal compiler. The app is signed for
# this Mac only (ad hoc), which is all a build made here needs to open; a
# release for other Macs needs a Developer ID and notarizing, later.
set -eu

repo=$(cd "$(dirname "$0")/../../.." && pwd)
desktop=$repo/desktop
out=$repo/dist/macos
app=$out/kennel.app

if [ "$(uname -s)" != Darwin ]; then
    echo "build.sh: this builds kennel on a Mac; on Linux use scripts/check-macos.sh" >&2
    exit 1
fi
if ! xcode-select -p >/dev/null 2>&1; then
    echo "kennel needs Apple's command line tools. Run this, then this script again:" >&2
    echo "  xcode-select --install" >&2
    exit 1
fi
if ! command -v cargo >/dev/null 2>&1; then
    if [ -x "$HOME/.cargo/bin/cargo" ]; then
        PATH=$HOME/.cargo/bin:$PATH
    else
        echo "kennel needs Rust. Install it with this, then open a new terminal and run this script again:" >&2
        echo "  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh" >&2
        exit 1
    fi
fi

echo "building kennel (the first build takes a few minutes)..."
(cd "$desktop" && cargo build --profile desktop -p kennel-desktop --features mac-test)
target=${CARGO_TARGET_DIR:-$repo/target}
bin=$target/desktop/kennel-desktop
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$desktop/Cargo.toml" | head -n 1)

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/kennel-desktop"

# The icon: iconutil wants each size under its own name, a 2x one being the
# next size up.
iconset=$(mktemp -d)/kennel.iconset
mkdir -p "$iconset"
png=$desktop/assets/icons-png
cp "$png/kennel-16.png" "$iconset/icon_16x16.png"
cp "$png/kennel-32.png" "$iconset/icon_16x16@2x.png"
cp "$png/kennel-32.png" "$iconset/icon_32x32.png"
cp "$png/kennel-64.png" "$iconset/icon_32x32@2x.png"
cp "$png/kennel-128.png" "$iconset/icon_128x128.png"
cp "$png/kennel-256.png" "$iconset/icon_128x128@2x.png"
cp "$png/kennel-256.png" "$iconset/icon_256x256.png"
cp "$png/kennel-512.png" "$iconset/icon_256x256@2x.png"
cp "$png/kennel-512.png" "$iconset/icon_512x512.png"
iconutil -c icns "$iconset" -o "$app/Contents/Resources/kennel.icns"
rm -rf "$(dirname "$iconset")"

cat >"$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>kennel</string>
    <key>CFBundleDisplayName</key><string>kennel</string>
    <key>CFBundleIdentifier</key><string>io.github.xevrion.kennel</string>
    <key>CFBundleExecutable</key><string>kennel-desktop</string>
    <key>CFBundleIconFile</key><string>kennel</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF

codesign --force --deep --sign - "$app"

echo
echo "built $app (kennel $version)"
echo "open it with: open \"$app\"  (or drag it into Applications)"
if [ "${1:-}" = "--open" ]; then
    open "$app"
fi
