#!/usr/bin/env bash
# Runs every check a pull request needs, in the order that fails fastest:
# formatting, clippy and the tests for the desktop app and the core library,
# the core library again on stable Rust, and the third-party license files.
#
#   scripts/check.sh            the checks, on this system
#   scripts/check.sh --all      also clippy for Windows and macOS from Linux
#                               (needs their targets, see CONTRIBUTING.md)
#   scripts/check.sh --literals only the design literals check, in a second
#
# It stops at the first failure and says which check it was. KENNEL_JOBS
# caps cargo's parallel jobs (GPUI builds take a lot of memory).

set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
jobs=${KENNEL_JOBS:-4}
all=false
literals_only=false
case "${1:-}" in
    --all) all=true ;;
    --literals) literals_only=true ;;
    "") ;;
    *) echo "usage: scripts/check.sh [--all | --literals]" >&2; exit 2 ;;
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

# Design literals. Colors come from Tokens and sizes from style.rs (AGENTS.md,
# "Use the design system"), so a view in desktop/src/ui that writes its own
# color or size drifts from every theme and from the rhythm the rest keeps.
# This finds them: hex colors (0xrrggbb, "#rrggbb", hex(0x..)), rgb, rgba,
# hsla, gpui's named colors and Hsla { .. } or Rgba { .. } built by hand,
# px(N), rems(N) and Pixels(N) of a number other than 0, and gpui's own
# steps (.gap_2(), .p_4(), .text_sm(), .rounded_md(), .rounded_t_lg(),
# .border_2(), .border_l_4()). A size built from style's names (px(S8),
# px(2. * S24)) is not a literal, nor is a 0 or a comment. Tests are skipped:
# they place things at made-up points to check the arithmetic, which are not
# the design.
#
# The places a literal belongs, or is allowed for now, are listed here, each
# with why: "file" allows the whole file, "file:text" one line in it that
# contains text (written twice, two lines), so a second literal added to the
# same file later fails. An entry that no longer matches anything fails too,
# so the list shrinks as literals are fixed.
allowed_literals=(
    # The palettes are where every theme's colors are written down.
    "palettes.rs"
    # Tokens are derived from the palettes here, and gpui-component's own
    # radii and text size are set at the interface size.
    "theme.rs"
    # The numbers the design is built from, and the rem size they scale by.
    "style.rs"
    # Each agent's logo keeps its vendor's brand inks.
    "logos.rs"
    # The color math: hex() itself, and the pure white and black every
    # token's contrast is measured against.
    "color.rs"
    # A theme's thumbnail is a picture of a window in miniature: its sizes
    # are the drawing's, a fixed fraction of the real ones.
    "swatch.rs"
    # KENNEL_DEMO steps (debug builds only) open menus at fixed points of
    # the window for screenshots.
    "demo.rs"
    "menu.rs:Menu::new(id, point(px(180.), px(120.)))"
    "menu.rs:Menu::new(id, point(px(180.), px(120.)))"
    # Scroll offsets within a pixel of the end count as at the end.
    "confirm.rs:scroll.offset().y > px(1.)"
    "sidebar.rs:(top <= px(1.), top >= max - px(1.))"
    "settings.rs:offset <= -max + px(1.)"
    # Scrolls a path field to its end; the input clamps it to the text.
    "new_tab.rs:point(px(-1e6), px(0.))"
    # The one-pixel divider between a list and its detail column.
    "library.rs:width - detail_width - px(1.)"
    "who_wrote.rs:width - px(SIDE) - px(1.)"
    # A one-pixel edge drawn as a shadow, as wide as a border.
    "settings.rs:spread_radius: px(1.)"
    # The shared focus ring, two pixels wide.
    "controls.rs:.border_2()"
    # The note field sits a pixel lower than centered on a two-line row,
    # so it doesn't cut into the name (notes.rs says why).
    "notes.rs:el.bottom(px(1.))"
    # Not in style.rs yet: where the more menu opens when its button hasn't
    # been laid out, the account menu's drop below the pointer, the pane
    # status pill's height and two 1 px radii.
    "pane.rs:point(px(-200.), px(16.))"
    "pane.rs:e.position() + point(px(0.), px(16.))"
    "pane.rs:.h(px(18.))"
    "panes.rs:.rounded(px(1.))"
    "tab_row.rs:.rounded(px(1.))"
)

# Prints every literal in the .rs files under one folder, its subfolders
# too, that the entries after it don't allow, as file:line: text with the
# path from that folder, and every entry that matched nothing. Fails when it
# printed anything.
design_literals() {
    local dir=$1
    shift
    local all=() f
    while IFS= read -r -d '' f; do
        all+=("$f")
    done < <(find "$dir" -type f -name '*.rs' -print0 | sort -z)
    ((${#all[@]})) || return 0
    # Modules declared as tests only (#[cfg(test)] mod x;): x.rs, or the
    # folder x/ with everything in it, beside a mod.rs or under foo/ for foo.rs.
    local tests
    tests=$(awk '
        FNR == 1 {
            p = 0
            base = FILENAME
            if (base ~ /\/mod\.rs$/) sub(/\/mod\.rs$/, "", base)
            else sub(/\.rs$/, "", base)
        }
        p && /^mod [a-z0-9_]+;/ {
            m = $0
            sub(/^mod /, "", m)
            sub(/;.*/, "", m)
            print base "/" m ".rs"
            print base "/" m "/"
        }
        { p = ($0 ~ /^#\[cfg\(test\)\]/) }
    ' "${all[@]}")
    local files=() t skip
    for f in "${all[@]}"; do
        skip=false
        while IFS= read -r t; do
            [[ -n "$t" ]] || continue
            if [[ "$f" == "$t" || ("$t" == */ && "$f" == "$t"*) ]]; then
                skip=true
                break
            fi
        done <<<"$tests"
        $skip || files+=("$f")
    done
    ((${#files[@]})) || return 0
    DIR="$dir/" ALLOWED=$(printf '%s\n' "$@") awk '
        BEGIN {
            n = split(ENVIRON["ALLOWED"], allowed, "\n")
            for (i = 1; i <= n; i++) {
                at = index(allowed[i], ":")
                file[i] = at ? substr(allowed[i], 1, at - 1) : allowed[i]
                text[i] = at ? substr(allowed[i], at + 1) : ""
            }
            bad = 0
        }
        FNR == 1 {
            name = substr(FILENAME, length(ENVIRON["DIR"]) + 1)
            testing = 0
            prev = ""
        }
        # A test module runs to the brace that closes it, which rustfmt puts
        # at the start of a line; code after it is checked again. One that
        # closes on the line it opens (mod tests {}) is only that line.
        prev ~ /^#\[cfg\(test\)\]/ && /^mod [a-z0-9_]+ \{/ {
            prev = $0
            if (!/\}[[:space:]]*$/) testing = 1
            next
        }
        { prev = $0 }
        testing && /^\}/ { testing = 0; next }
        testing { next }
        {
            line = $0
            sub(/^[[:space:]]*\/\/.*/, "", line)
            sub(/[[:space:]]\/\/.*/, "", line)
            # A zero is no size, so it is fine anywhere.
            gsub(/(px|rems?|Pixels)\([[:space:]]*-?0+\.?0*(_?f32)?[[:space:]]*\)/, "", line)
            # A function that returns a color or a type that implements one
            # names it before a brace too, and builds nothing.
            gsub(/(->|for|impl)[[:space:]]+(Hsla|Rgba)[[:space:]]*\{/, "", line)
            if (!literal(line)) next
            for (i = 1; i <= n; i++) {
                if (file[i] != name) continue
                if (text[i] == "" || (!used[i] && index($0, text[i]))) {
                    used[i] = 1
                    next
                }
            }
            sub(/^[[:space:]]+/, "")
            print name ":" FNR ": " $0
            bad = 1
        }
        function literal(s) {
            return s ~ /(^|[^A-Za-z0-9_])0x[0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F][0-9a-fA-F]/ \
                || s ~ /"#[0-9a-fA-F][0-9a-fA-F][0-9a-fA-F]([0-9a-fA-F][0-9a-fA-F][0-9a-fA-F]([0-9a-fA-F][0-9a-fA-F])?)?"/ \
                || s ~ /(^|[^A-Za-z0-9_])(hex|rgb|rgba)\([[:space:]]*[0-9]/ \
                || s ~ /(^|[^A-Za-z0-9_])(hsl|hsla)\([[:space:]]*-?[0-9.]/ \
                || s ~ /(^|[^A-Za-z0-9_.])(white|black|red|green|blue|yellow|opaque_grey)\(/ \
                || s ~ /(^|[^A-Za-z0-9_])(Hsla|Rgba)[[:space:]]*\{/ \
                || s ~ /(^|[^A-Za-z0-9_.])(px|rems?|Pixels)\([[:space:]]*-?[0-9][0-9_]*\.?[0-9]*([eE]-?[0-9]+)?(_?f32)?[[:space:]]*\)/ \
                || s ~ /\.(w|h|size|gap|gap_x|gap_y|p|px|py|pt|pb|pl|pr|m|mx|my|mt|mb|ml|mr|top|bottom|left|right|inset|min_w|min_h|max_w|max_h)_([0-9]+p5|[1-9][0-9]*|px)\(\)/ \
                || s ~ /\.text_(xs|sm|base|md|lg|[2-9]?xl)\(\)/ \
                || s ~ /\.rounded(_(t|b|l|r|tl|tr|bl|br))?_(xs|sm|md|lg|[2-9]?xl)\(\)/ \
                || s ~ /\.border(_(t|b|l|r|x|y))?_([2-9]|[1-9][0-9]+)\(\)/
        }
        END {
            for (i = 1; i <= n; i++) {
                if (allowed[i] != "" && !used[i]) {
                    print "no longer needed, remove it from allowed_literals: \"" allowed[i] "\""
                    bad = 1
                }
            }
            exit bad
        }
    ' "${files[@]}"
}

# The check checks itself, on a folder of its own: each kind of literal fails
# in a view, and what the rules or the entries allow passes. A subshell, so
# its folder goes however it ends.
design_literals_self_test() (
    dir=$(mktemp -d)
    trap 'rm -rf "$dir"' EXIT
    planted=(
        'let c = hex(0x3a4150);'
        'let c = rgb(0x3a4150);'
        'let c = rgba(0x3a415080);'
        'let c = hsla(0.6, 0.2, 0.3, 1.);'
        'let c = gpui::black();'
        'const INK: &str = "#3a4150";'
        'const INK: u32 = 0x3a4150;'
        'div().w(px(13.))'
        'div().top(px(-4.))'
        'div().h(px(0.5))'
        'div().text_size(rems(0.75))'
        'div().gap_2()'
        'div().p_1p5()'
        'div().text_sm()'
        'div().rounded_md()'
        'div().border_2()'
        'div().text_base()'
        'div().rounded_t_md()'
        'div().rounded_tl_lg()'
        'div().border_t_2()'
        'div().border_l_4()'
        'div().w(px(13.0_f32))'
        'div().w(px(13f32))'
        'let w = Pixels(13.);'
        'let c = Hsla { h: 0.6, s: 0.2, l: 0.3, a: 1. };'
        'let c = gpui::Rgba { r: 0.1, g: 0.2, b: 0.3, a: 1. };'
    )
    clean=(
        '// A view with nothing hard-coded: px(13.) in a comment is fine.'
        'div().w(px(S8)).h(px(2. * S24)).top(px(0.)).left(px(-0.))'
        'div().min_w_0().top_0().size_full().border_1().w_1_2().bg(t.accent)'
        'let at = point(px(0.), px(0.)); div().border_color(transparent_black());'
        'let w = self.px(4.) + set_cell_px(3.); // a method, not style px(4.)'
        'fn ink(t: &Tokens) -> Hsla { t.text }'
        'div().rounded_full().rounded_t(px(S4)).border_t_1().w(Pixels(0.))'
    )
    tests=('#[cfg(test)]' 'mod tests {' '    let at = point(px(100.), px(40.));' '}')
    for line in "${planted[@]}"; do
        printf '%s\n' "${clean[@]}" "$line" "${tests[@]}" >"$dir/view.rs"
        if design_literals "$dir" >/dev/null; then
            echo "self-test: missed $line" >&2
            exit 1
        fi
    done
    printf '%s\n' "${clean[@]}" "${tests[@]}" 'div().w(px(13.))' >"$dir/view.rs"
    if design_literals "$dir" >/dev/null; then
        echo "self-test: missed a literal after a test module" >&2
        exit 1
    fi
    printf '%s\n' '#[cfg(test)]' 'mod tests { use super::*; }' 'div().w(px(13.))' >"$dir/view.rs"
    if design_literals "$dir" >/dev/null; then
        echo "self-test: missed a literal after a one-line test module" >&2
        exit 1
    fi
    printf '%s\n' "${clean[@]}" "${tests[@]}" >"$dir/view.rs"
    printf '%s\n' 'const RED: u32 = 0xff0000;' >"$dir/palettes.rs"
    printf '%s\n' 'div().h(px(18.))' 'div().w(px(S8))' >"$dir/pill.rs"
    allowed=("palettes.rs" "pill.rs:.h(px(18.))")
    if ! design_literals "$dir" "${allowed[@]}"; then
        echo "self-test: flagged what is allowed" >&2
        exit 1
    fi
    printf '%s\n' 'div().h(px(18.))' >"$dir/other.rs"
    if design_literals "$dir" "${allowed[@]}" >/dev/null; then
        echo "self-test: an entry for one file allowed another" >&2
        exit 1
    fi
    rm "$dir/other.rs"
    printf '%s\n' 'div().h(px(18.))' 'div().w(px(S8))' 'div().h(px(18.))' >"$dir/pill.rs"
    if design_literals "$dir" "${allowed[@]}" >/dev/null; then
        echo "self-test: an entry for one line allowed two" >&2
        exit 1
    fi
    if ! design_literals "$dir" "${allowed[@]}" "pill.rs:.h(px(18.))"; then
        echo "self-test: an entry written twice didn't allow two lines" >&2
        exit 1
    fi
    printf '%s\n' 'div().h(px(18.))' 'div().w(px(S8))' >"$dir/pill.rs"
    if design_literals "$dir" "${allowed[@]}" "pill.rs:.w(px(9.))" >/dev/null; then
        echo "self-test: kept an entry that matches nothing" >&2
        exit 1
    fi
    printf '%s\n' 'mod view;' '#[cfg(test)]' 'mod checks;' >"$dir/mod.rs"
    printf '%s\n' 'let at = point(px(100.), px(40.));' >"$dir/checks.rs"
    if ! design_literals "$dir" "${allowed[@]}"; then
        echo "self-test: read a file mod.rs keeps for tests" >&2
        exit 1
    fi
    mkdir -p "$dir/checks" "$dir/cards"
    printf '%s\n' 'let at = point(px(100.), px(40.));' >"$dir/checks/more.rs"
    if ! design_literals "$dir" "${allowed[@]}"; then
        echo "self-test: read a folder mod.rs keeps for tests" >&2
        exit 1
    fi
    printf '%s\n' 'div().w(px(13.))' >"$dir/cards/deck.rs"
    if design_literals "$dir" "${allowed[@]}" >/dev/null; then
        echo "self-test: missed a literal in a subfolder" >&2
        exit 1
    fi
    if ! design_literals "$dir" "${allowed[@]}" "cards/deck.rs"; then
        echo "self-test: an entry with a folder didn't allow its file" >&2
        exit 1
    fi
)

step "design literals"
design_literals_self_test || fail "design literals self-test"
design_literals "$repo/desktop/src/ui" "${allowed_literals[@]}" \
    || fail "design literals (take colors from Tokens and sizes from style.rs, or allow one in scripts/check.sh with why)"
if $literals_only; then
    echo
    echo "design literals passed"
    exit 0
fi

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
