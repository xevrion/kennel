#!/bin/sh
# Builds Kennel on a Mac and wraps it as Kennel.app, for testing. Run it on
# the Mac itself, from a clone of the repository:
#
#   desktop/packaging/macos/build.sh            build dist/macos/Kennel.app
#   desktop/packaging/macos/build.sh --open     build it, then open it
#   desktop/packaging/macos/build.sh --release  one app for Apple silicon and
#       Intel, zipped as dist/macos/kennel-VERSION-macos-universal.zip
#
# Needs Apple's command line tools (xcode-select --install) and Rust
# (rustup; desktop/rust-toolchain.toml picks the version). Full Xcode is not
# needed for a test build: the `mac-test` feature has GPUI compile its Metal
# shaders when the app starts instead of with Xcode's Metal compiler. A
# release build compiles them with Xcode's, so it needs full Xcode (the
# release workflow's Mac has it).
#
# The app is signed with the first "Developer ID Application" identity in
# the keychain, under the hardened runtime, so every build keeps one
# identity and macOS keeps the permissions it gave Kennel. Without one it is
# signed ad hoc, which opens without a warning only when it arrives without
# the quarantine mark (the one-line install). KENNEL_SIGN_IDENTITY names
# another identity (its name or SHA-1), and "-" asks for ad hoc. Notarizing
# is left to the release workflow.
set -eu

repo=$(cd "$(dirname "$0")/../../.." && pwd)
desktop=$repo/desktop
out=$repo/dist/macos
app=$out/Kennel.app
release=
[ "${1:-}" = --release ] && release=1

if [ "$(uname -s)" != Darwin ]; then
    echo "build.sh: this builds Kennel on a Mac; on Linux use scripts/check-macos.sh" >&2
    exit 1
fi
if ! xcode-select -p >/dev/null 2>&1; then
    echo "Kennel needs Apple's command line tools. Run this, then this script again:" >&2
    echo "  xcode-select --install" >&2
    exit 1
fi
if ! command -v cargo >/dev/null 2>&1; then
    if [ -x "$HOME/.cargo/bin/cargo" ]; then
        PATH=$HOME/.cargo/bin:$PATH
    else
        echo "Kennel needs Rust. Install it with this, then open a new terminal and run this script again:" >&2
        echo "  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh" >&2
        exit 1
    fi
fi

# The Rust desktop/rust-toolchain.toml pins, first on the PATH. A cargo
# and rustc that are not rustup's proxies (links straight into another
# toolchain, say) ignore the pin, and a newer Rust can fail to strip the
# binary, its rust-objcopy aborting.
if command -v rustup >/dev/null 2>&1; then
    channel=$(sed -n 's/^channel = "\(.*\)"/\1/p' "$desktop/rust-toolchain.toml")
    if ! rustup which --toolchain "$channel" cargo >/dev/null 2>&1; then
        rustup toolchain install --profile minimal "$channel"
    fi
    PATH=$(dirname "$(rustup which --toolchain "$channel" cargo)"):$PATH
fi

echo "Building Kennel (the first build takes a few minutes)…"
target=${CARGO_TARGET_DIR:-$repo/target}
if [ -n "$release" ]; then
    # Both kinds of Mac, joined into one binary.
    (cd "$desktop" && rustup target add aarch64-apple-darwin x86_64-apple-darwin)
    for arch in aarch64 x86_64; do
        (cd "$desktop" && cargo build --locked --profile desktop -p kennel-desktop --target "$arch-apple-darwin")
    done
    mkdir -p "$out"
    bin=$out/kennel-desktop-universal
    lipo -create -output "$bin" \
        "$target/aarch64-apple-darwin/desktop/kennel-desktop" \
        "$target/x86_64-apple-darwin/desktop/kennel-desktop"
else
    (cd "$desktop" && cargo build --profile desktop -p kennel-desktop --features mac-test)
    bin=$target/desktop/kennel-desktop
fi
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$desktop/Cargo.toml" | head -n 1)

# Older builds made kennel.app. A Mac's disk ignores case, so removing
# Kennel.app removes that one too; naming both covers a disk that doesn't,
# and the folder is made again with the new name, never renamed in place.
rm -rf "$out/kennel.app" "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/kennel-desktop"

# The icon: iconutil wants each size under its own name, a 2x one being the
# next size up. The PNGs are kennel-mac.svg's, on Apple's icon grid, so the
# icon sits the same size as the Dock's others.
iconset=$(mktemp -d)/kennel.iconset
mkdir -p "$iconset"
png=$desktop/assets/icons-mac
cp "$png/kennel-16.png" "$iconset/icon_16x16.png"
cp "$png/kennel-32.png" "$iconset/icon_16x16@2x.png"
cp "$png/kennel-32.png" "$iconset/icon_32x32.png"
cp "$png/kennel-64.png" "$iconset/icon_32x32@2x.png"
cp "$png/kennel-128.png" "$iconset/icon_128x128.png"
cp "$png/kennel-256.png" "$iconset/icon_128x128@2x.png"
cp "$png/kennel-256.png" "$iconset/icon_256x256.png"
cp "$png/kennel-512.png" "$iconset/icon_256x256@2x.png"
cp "$png/kennel-512.png" "$iconset/icon_512x512.png"
cp "$png/kennel-1024.png" "$iconset/icon_512x512@2x.png"
iconutil -c icns "$iconset" -o "$app/Contents/Resources/kennel.icns"
rm -rf "$(dirname "$iconset")"

cat >"$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>Kennel</string>
    <key>CFBundleDisplayName</key><string>Kennel</string>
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

# The identity by its SHA-1, so two certificates with one name can't make
# codesign refuse it as ambiguous.
identity=${KENNEL_SIGN_IDENTITY-}
if [ -z "$identity" ]; then
    identity=$(security find-identity -v -p codesigning 2>/dev/null |
        awk '/"Developer ID Application: / { print $2; exit }')
    identity=${identity:--}
fi
if [ "$identity" = - ]; then
    if [ -z "${KENNEL_SIGN_IDENTITY-}" ]; then
        echo "Signing ad hoc: no Developer ID Application identity in the keychain"
    else
        echo "Signing ad hoc"
    fi
    codesign --force --sign - "$app"
else
    echo "Signing as $(security find-identity -v -p codesigning | grep -F "$identity" | sed 's/^[^"]*//' | head -n 1)"
    # Inside out, the program and then the bundle, whose signature covers it.
    # No --deep, which would give anything nested the bundle's options.
    for item in "$app/Contents/MacOS/kennel-desktop" "$app"; do
        codesign --force --timestamp --options runtime \
            --entitlements "$desktop/packaging/macos/kennel.entitlements" \
            --sign "$identity" "$item"
    done
fi
codesign --verify --deep --strict "$app"
if [ "$identity" != - ] && [ -z "$release" ]; then
    # Gatekeeper's view. A build that isn't notarized is rejected here, which
    # is expected for a local build.
    spctl -a -vv "$app" 2>&1 || true
fi

if [ -n "$release" ]; then
    zip=$out/kennel-$version-macos-universal.zip
    rm -f "$zip"
    # ditto keeps the bundle's signature and modes the way Finder expects.
    ditto -c -k --keepParent "$app" "$zip"
    echo "Packed $zip"
    exit 0
fi

echo
echo "Built $app (Kennel $version)"
echo "Open it with: open \"$app\"  (or drag it into Applications)"
if [ "${1:-}" = "--open" ]; then
    open "$app"
fi
