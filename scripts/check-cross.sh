#!/bin/sh
# Type-checks kennel for Linux and Windows from a machine that is neither, a
# Mac for example: `cargo check` or `cargo clippy --target ...` over the whole
# workspace. It only type-checks. Nothing is linked or run, so a pass says
# the Rust compiles for that system, not that kennel works there; that still
# needs a real Linux machine or Windows PC (scripts/check.sh,
# desktop/packaging/windows/build.sh).
#
#   scripts/check-cross.sh                   check for Linux and Windows
#   scripts/check-cross.sh clippy            clippy with -D warnings instead
#   scripts/check-cross.sh clippy windows    one system: linux or windows
#   scripts/check-cross.sh check linux -p kennel   extra arguments go to cargo
#
# It runs the first cargo on PATH. Through rustup's proxies that is the
# toolchain desktop/rust-toolchain.toml pins, and RUSTUP_TOOLCHAIN=stable
# tries another; with a plain cargo, put the toolchain's bin folder first on
# PATH instead. Newer clippy lints show up only on newer toolchains, so try
# both.
#
# Needs: rustup target add x86_64-unknown-linux-gnu x86_64-pc-windows-msvc
# (for each toolchain you use), and clang. Everything it writes goes under
# ~/.cache/kennel-cross-check (or $KENNEL_CROSS_CHECK_DIR); delete that folder
# to get the space back.
#
# Why the stand-ins: a few build scripts run C tools for the target before
# any Rust compiles. They are replaced with ones that do just enough for a
# check, written into the cache folder:
# - pkg-config (freetype-sys, wayland) says every library is there, with no
#   flags. RUST_FONTCONFIG_DLOPEN=1 keeps fontconfig from asking at all.
# - wayland-backend's log shim is compiled by clang for Linux against a
#   one-line stdio.h, since there is no Linux sysroot.
# - llvm-rc (the Windows icon and manifest, desktop/build.rs and gpui's)
#   writes an empty resource file.
#
# Builds are capped at 3 jobs (KENNEL_JOBS changes that).

set -eu

repo=$(cd "$(dirname "$0")/.." && pwd)
cache=${KENNEL_CROSS_CHECK_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/kennel-cross-check}
jobs=${KENNEL_JOBS:-3}
linux=x86_64-unknown-linux-gnu
windows=x86_64-pc-windows-msvc

mode=check
case "${1:-}" in
check | clippy)
    mode=$1
    shift
    ;;
-h | --help)
    sed -n '2,35p' "$0" | sed 's/^# \{0,1\}//'
    exit 0
    ;;
esac
systems="linux windows"
case "${1:-}" in
linux | windows)
    systems=$1
    shift
    ;;
esac

if ! command -v clang >/dev/null 2>&1; then
    echo "check-cross: clang not found. Install clang." >&2
    exit 1
fi
installed=$(cd "$repo/desktop" && rustup target list --installed)
for system in $systems; do
    eval "target=\$$system"
    if ! echo "$installed" | grep -qx "$target"; then
        echo "check-cross: the $target target is missing. From desktop/: rustup target add $target" >&2
        exit 1
    fi
done

mkdir -p "$cache/bin" "$cache/include"
free_kb=$(df -Pk "$cache" | awk 'NR == 2 { print $4 }')
if [ "$free_kb" -lt 6000000 ]; then
    echo "check-cross: only $((free_kb / 1024)) MB free under $cache; a check of both needs about 4 GB" >&2
    exit 1
fi

cat >"$cache/bin/pkg-config" <<'EOF'
#!/bin/sh
# Every library is there, with no flags: enough for a check, which never links.
for a in "$@"; do
    [ "$a" = --modversion ] && { echo 99.0; exit 0; }
done
exit 0
EOF
cat >"$cache/bin/llvm-rc" <<'EOF'
#!/bin/sh
# Answers like llvm-rc and writes an empty resource file: a check never links it.
case "${1:-}" in
"/?" | -V) printf 'OVERVIEW: Resource Converter\n  /no-preprocess\n'; exit 0 ;;
esac
while [ $# -gt 0 ]; do
    [ "$1" = /fo ] && { : >"$2"; exit 0; }
    shift
done
exit 0
EOF
cat >"$cache/include/stdio.h" <<'EOF'
#include <stdarg.h>
int vsnprintf(char *, unsigned long, const char *, va_list);
EOF
chmod +x "$cache/bin/pkg-config" "$cache/bin/llvm-rc"

export PKG_CONFIG="$cache/bin/pkg-config" PKG_CONFIG_ALLOW_CROSS=1 RUST_FONTCONFIG_DLOPEN=1
export CC_x86_64_unknown_linux_gnu=clang CXX_x86_64_unknown_linux_gnu=clang++ AR_x86_64_unknown_linux_gnu=ar
export CFLAGS_x86_64_unknown_linux_gnu="--target=$linux -isystem $cache/include"
export CC_x86_64_pc_windows_msvc=clang CFLAGS_x86_64_pc_windows_msvc="--target=$windows"
export RC_x86_64_pc_windows_msvc="$cache/bin/llvm-rc"
export CARGO_TARGET_DIR="$cache/target"

# --keep-going: one crate's errors don't hide another's.
if [ "$mode" = clippy ]; then
    set -- --workspace --all-targets --keep-going "$@" -- -D warnings
else
    set -- --workspace --all-targets --keep-going "$@"
fi

cd "$repo/desktop"
failed=""
for system in $systems; do
    eval "target=\$$system"
    echo "type-checking kennel for $target (cargo $mode, $jobs jobs; nothing is linked or run)"
    cargo "$mode" --target "$target" -j "$jobs" "$@" || failed="$failed $system"
done
if [ -n "$failed" ]; then
    echo "check-cross: failed for$failed" >&2
    exit 1
fi
