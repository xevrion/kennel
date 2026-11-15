#!/usr/bin/env bash
# Runs every check a pull request needs, in the order that fails fastest:
# formatting, clippy and the tests for the desktop app and the core library,
# the core library again on stable Rust, and the third-party license files.
#
#   scripts/check.sh          the checks, on this system
#   scripts/check.sh --all    also clippy for Windows and macOS from Linux
#                             (needs their targets, see CONTRIBUTING.md)
#
# It stops at the first failure and says which check it was. KENNEL_JOBS
# caps cargo's parallel jobs (GPUI builds take a lot of memory).

set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
jobs=${KENNEL_JOBS:-4}
all=false
case "${1:-}" in
    --all) all=true ;;
    "") ;;
    *) echo "usage: scripts/check.sh [--all]" >&2; exit 2 ;;
esac

step() {
    echo
    echo "== $1"
}

fail() {
    echo
    echo "check failed: $1" >&2
    exit 1
}

cd "$repo/desktop"

step "formatting"
cargo fmt --all --check || fail "formatting (run: cd desktop && cargo fmt --all)"

step "clippy"
cargo clippy --workspace --all-targets -j "$jobs" -- -D warnings || fail "clippy"

step "tests"
cargo test --workspace -j "$jobs" || fail "tests"

# The core library builds and passes its tests on stable Rust from the repo
# root too, not only on the desktop app's pinned 1.95.
cd "$repo"
step "core library on stable"
cargo +stable test -q -p kennel -j "$jobs" || fail "core library tests on stable"

step "license files"
scripts/licenses.sh --check || fail "license files (run: scripts/licenses.sh)"

if command -v cargo-deny >/dev/null 2>&1; then
    step "cargo deny"
    cargo deny --workspace check || fail "cargo deny"
fi

if $all; then
    step "clippy for Windows"
    desktop/packaging/windows/build.sh clippy || fail "clippy for Windows"
    step "clippy for macOS"
    scripts/check-macos.sh clippy || fail "clippy for macOS"
fi

echo
echo "all checks passed"
