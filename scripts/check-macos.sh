#!/bin/sh
# Compile-checks kennel for macOS (Apple silicon) on Linux, without a Mac or
# Apple's SDK: `cargo check --target aarch64-apple-darwin` over the whole
# workspace. It only type-checks; building, linking and running need a Mac.
#
#   scripts/check-macos.sh                  check the desktop app and the core library
#   scripts/check-macos.sh clippy           clippy with -D warnings instead
#   scripts/check-macos.sh check -p kennel  extra arguments go to cargo
#
# Needs: rustup target add aarch64-apple-darwin --toolchain 1.95.0, and
# rsync. Everything it writes goes under ~/.cache/kennel-macos-check (or
# $KENNEL_MACOS_CHECK_DIR); delete that folder to get the space back.
#
# Why the detour: gpui-pre-apple's build script tests the system it runs on
# (`#[cfg(target_os = "macos")]`) instead of the target, so on Linux it never
# writes the Metal shader file its code includes, and every cross check stops
# there. This script keeps a copy of that crate whose build script reads
# CARGO_CFG_TARGET_OS instead, and points cargo at it with
# `--config patch.crates-io.gpui-pre-apple.path=...`. A patch rewrites
# Cargo.lock, so the check runs on a copy of this checkout (with your
# uncommitted changes) and the real Cargo.lock is never touched.
#
# Builds are capped at 4 GB of memory and 3 jobs (KENNEL_JOBS changes that).

set -eu

repo=$(cd "$(dirname "$0")/.." && pwd)
target=aarch64-apple-darwin
cache=${KENNEL_MACOS_CHECK_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/kennel-macos-check}
jobs=${KENNEL_JOBS:-3}

mode=check
case "${1:-}" in
check | clippy)
    mode=$1
    shift
    ;;
-h | --help)
    sed -n '2,23p' "$0" | sed 's/^# \{0,1\}//'
    exit 0
    ;;
esac

need() {
    if ! command -v "$1" >/dev/null 2>&1; then
        echo "check-macos: $1 not found. $2" >&2
        exit 1
    fi
}
need rsync "Install rsync."
need git "Install git."
if ! (cd "$repo/desktop" && rustup target list --installed) | grep -qx "$target"; then
    echo "check-macos: the $target target is missing. From desktop/: rustup target add $target" >&2
    exit 1
fi

mkdir -p "$cache"
free_kb=$(df -Pk "$cache" | awk 'NR == 2 { print $4 }')
if [ "$free_kb" -lt 3000000 ]; then
    echo "check-macos: only $((free_kb / 1024)) MB free under $cache; a check needs about 1.5 GB" >&2
    exit 1
fi

# A copy of the checkout: tracked files plus new ones git doesn't ignore, so
# uncommitted work is checked too. Copied fresh each run, with modification
# times kept so cargo only rechecks what changed. git still lists tracked
# files deleted but not yet staged; rsync skips those instead of failing.
src="$cache/kennel"
rm -rf "$src"
mkdir -p "$src"
(cd "$repo" && git ls-files -z --cached --others --exclude-standard -- \
    Cargo.toml Cargo.lock .cargo src desktop LICENSE README.md) |
    rsync -a --ignore-missing-args --from0 --files-from=- "$repo/" "$src/"

# The patched gpui-pre-apple, made once per version from cargo's own copy.
apple_manifest=$(cd "$src/desktop" && cargo metadata --format-version 1 --filter-platform "$target" |
    grep -o '"manifest_path":"[^"]*/gpui-pre-apple-[0-9][^"/]*/Cargo.toml"' | head -n 1 |
    sed 's/^"manifest_path":"//; s/"$//')
if [ -z "$apple_manifest" ]; then
    echo "check-macos: gpui-pre-apple is not in the dependency tree any more; this script can go" >&2
    exit 1
fi
apple_src=$(dirname "$apple_manifest")
patched="$cache/$(basename "$apple_src")"
if [ ! -f "$patched/.kennel-patched" ]; then
    rm -rf "$patched"
    cp -R "$apple_src" "$patched"
    chmod -R u+w "$patched"
    sed -i \
        -e '/^ *#\[cfg(any(target_os = "macos", target_os = "ios"))\]$/d' \
        -e 's/^    apple_build::run();$/    if matches!(std::env::var("CARGO_CFG_TARGET_OS").as_deref(), Ok("macos" | "ios")) {\n        apple_build::run();\n    }/' \
        "$patched/build.rs"
    # Cargo picks a build dependency's platform by the host too, so cbindgen
    # has to be unconditional for the build script above to compile.
    sed -i 's/^\[target\.[^]]*\.build-dependencies\.cbindgen\]$/[build-dependencies.cbindgen]/' \
        "$patched/Cargo.toml"
    if ! grep -q 'CARGO_CFG_TARGET_OS").as_deref(), Ok("macos"' "$patched/build.rs" ||
        grep -q 'cfg(any(target_os' "$patched/build.rs" ||
        ! grep -qx '\[build-dependencies\.cbindgen\]' "$patched/Cargo.toml"; then
        echo "check-macos: $(basename "$apple_src") changed; update the patch in $0" >&2
        exit 1
    fi
    touch "$patched/.kennel-patched"
fi

cap=""
if command -v systemd-run >/dev/null 2>&1; then
    cap="systemd-run --user --scope -q -p MemoryMax=4G -p MemorySwapMax=0"
fi
# --keep-going: one crate's errors don't hide another's.
if [ "$mode" = clippy ]; then
    set -- --workspace --all-targets --keep-going "$@" -- -D warnings
else
    set -- --workspace --all-targets --keep-going "$@"
fi

echo "checking kennel for $target (cargo $mode, $jobs jobs)"
cd "$src/desktop"
# shellcheck disable=SC2086 # $cap is a command line, split on purpose
CARGO_TARGET_DIR="$cache/target" \
    $cap cargo "$mode" --target "$target" -j "$jobs" \
    --config "patch.crates-io.gpui-pre-apple.path=\"$patched\"" "$@"
