# Contributing to kennel

Thanks for wanting to help. kennel stays small on purpose, so the best
contributions fix something that bothers you every day: a bug, a rough
edge, a missing key. Read "What kennel is not" in [TODO.md](TODO.md) before
proposing a bigger feature, and open an issue first so we can agree on the
shape before you write it.

## Building

The desktop app needs Rust 1.95 (pinned in `desktop/rust-toolchain.toml`,
rustup picks it up) and GPUI's system libraries. On Ubuntu or Debian:

```sh
sudo apt install pkg-config libfontconfig-dev libfreetype-dev libxkbcommon-dev \
  libxkbcommon-x11-dev libwayland-dev libvulkan-dev libx11-xcb-dev libxcb1-dev
```

On Fedora:

```sh
sudo dnf install pkgconf fontconfig-devel freetype-devel libxkbcommon-devel \
  libxkbcommon-x11-devel wayland-devel vulkan-loader-devel libxcb-devel
```

Then, always from `desktop/`:

```sh
cd desktop
cargo run                      # the desktop app
cargo test --workspace         # desktop and core tests
```

From the repo root, plain `cargo run` builds the older terminal UI on stable
Rust. It shares the core library and `tabs.json` with the desktop app and has
to keep working, but new features go into the desktop app.

To try kennel without touching your own tabs, point it at another state
folder: `KENNEL_STATE_DIR=/tmp/kennel-test cargo run`.

## Before you open a pull request

- `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`
  and `cargo test --workspace` pass, and so does
  `cargo deny --manifest-path ../Cargo.toml --workspace check` (licenses).
- Old state files still load: new fields in `tabs.json` or `desktop.json` are
  optional, and nothing an older kennel wrote gets thrown away.
- kennel never writes to `~/.claude`, `~/.codex` or any other tool's config,
  never reads login tokens, and never sends anything over the network. Keep
  it that way.
- Anything you can see or press is in `desktop/README.md` and the in-app key
  list (`alt+/`).
- Comments say why, in plain words. Commit messages are one line.

## Contributor agreement

kennel is MIT licensed. So that the project can keep making licensing
decisions as one owner (for example offering it under another license
later), each contribution comes with this agreement:

> By submitting a contribution to kennel, I confirm that I wrote it or
> otherwise have the right to submit it, and I grant Yash Bavadiya and
> anyone who receives kennel from him a perpetual, worldwide, non-exclusive,
> royalty-free, irrevocable license to use, copy, modify, distribute,
> sublicense and relicense my contribution, under the MIT license or any
> other license. I keep the copyright to my contribution.

Opening a pull request means you agree to it. If you can't, say so in the
pull request and we'll talk.
