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

### Windows and macOS

kennel is being ported to Windows and macOS. Both already build from a
Linux machine with the scripts below, but much of what makes kennel useful
there is still to come: memory figures, notifications, the tray, a second
launch finding the first, and more (the table in
`desktop/src/platform/mod.rs` says what each system has). Code that differs
between systems goes in `src/platform` or `desktop/src/platform`, never
behind a `cfg` anywhere else. The scripts keep everything they write under
`~/.cache` (`KENNEL_WINDOWS_DIR` and `KENNEL_MACOS_CHECK_DIR` move it
elsewhere):

- **Windows:** `desktop/packaging/windows/build.sh` cross-compiles
  `kennel-desktop.exe` with [cargo-xwin](https://github.com/rust-cross/cargo-xwin)
  and stages it with GPUI's shader sources and a `run.bat` in
  `~/.cache/kennel-windows/kennel-desktop`, ready to copy to a Windows PC.
  `build.sh clippy` lints the Windows code instead. One-time setup:

  ```sh
  rustup target add x86_64-pc-windows-msvc --toolchain 1.95.0
  cargo install cargo-xwin
  sudo dnf install clang lld llvm   # for clang-cl, lld-link and llvm-rc
  ```

- **macOS:** `scripts/check-macos.sh` runs `cargo check` (or `clippy`) for
  Apple silicon. Building and running need a Mac. One-time setup:
  `rustup target add aarch64-apple-darwin --toolchain 1.95.0`.

The Windows build uses the `wintest` profile, which is for testing only: its
shaders are compiled when the app starts, from a path that only exists on
the machine `run.bat` set up.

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
- If `Cargo.lock` changed, `scripts/licenses.sh` has regenerated
  `THIRD_PARTY_LICENSES.md` and `THIRD_PARTY_NOTICES.txt`.
- A change people will notice has a line under "Unreleased" in
  [CHANGELOG.md](CHANGELOG.md), written for someone using kennel, not
  someone reading the code.
- Comments say why, in plain words. Commit messages are one line.

## Using AI tools

kennel is built with coding agents, inside kennel, so they are welcome
here. Two things are asked of you either way:

- **You understand every line you submit.** If you can't explain what a
  change does and how it fits the code around it, it isn't ready.
- **You ran it.** Tests passing is the start: open the app and use the
  thing you changed. Say in the pull request which agent you used, if any.

Issues and comments should be in your own words, short and to the point.
A pasted wall of generated text takes longer to read than to write.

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

## Releasing

For the maintainer. A release is a git tag `vX.Y.Z` and a GitHub release
carrying the files `desktop/packaging/release.sh` makes. Versions are plain
`X.Y.Z`: rpm and pacman have no room for a `-beta`.

1. **Bump the version** in `desktop/Cargo.toml` and the root `Cargo.toml`
   (the TUI keeps the same number), then run `cargo build` from `desktop/`
   so `Cargo.lock` follows. Add a `<release version="X.Y.Z" date="...">`
   with a line or two of notes at the top of `<releases>` in
   `desktop/packaging/io.github.xevrion.kennel.metainfo.xml`. If
   dependencies changed, run `scripts/licenses.sh`. Run the checks from
   "Before you open a pull request" and commit.
2. **Build the packages** from a clean checkout of that commit:
   `desktop/packaging/release.sh`. It refuses to run with uncommitted
   changes, while `THIRD_PARTY_LICENSES.md` or `THIRD_PARTY_NOTICES.txt` is
   out of date, or when the binary reports another version, and leaves in
   `dist/`:
   - `kennel-desktop-X.Y.Z-linux-x86_64.tar.xz`
   - `kennel_X.Y.Z_amd64.deb`
   - `kennel-X.Y.Z-1.x86_64.rpm`
   - `SHA256SUMS`

   It needs `rpmbuild`, `jq`, `ar` and `xz`, but not dpkg. The binary runs
   on the glibc it was built against or newer (2.39 from Fedora 43); the
   script prints it. Building inside an older distro reaches more people.
   Before uploading, try the `.deb` in a throwaway container:

   ```sh
   podman run --rm -it -v ./dist:/d:ro,Z ubuntu:24.04 bash
   # then, inside it:
   apt-get update && apt-get install -y /d/kennel_X.Y.Z_amd64.deb && kennel-desktop --version
   ```
3. **Commit the AUR update.** `release.sh` set `pkgver` and the tarball's
   checksum in `desktop/packaging/aur/kennel-bin/PKGBUILD` and rewrote its
   `.SRCINFO`. Commit both as "Release X.Y.Z".
4. **Tag and publish**:

   ```sh
   git tag -a vX.Y.Z -m "kennel X.Y.Z"
   git push origin main vX.Y.Z
   gh release create vX.Y.Z dist/kennel-desktop-X.Y.Z-linux-x86_64.tar.xz \
     dist/kennel_X.Y.Z_amd64.deb dist/kennel-X.Y.Z-1.x86_64.rpm dist/SHA256SUMS \
     --title "kennel X.Y.Z" --notes "..."
   ```

   Upload exactly the files from that run: the AUR checksum is for that
   tarball, and a second build produces a different binary.
5. **Update the AUR.** On an Arch machine or container, for `kennel-bin`
   every release, and for `kennel-git` only when its PKGBUILD changes:

   ```sh
   git clone ssh://aur@aur.archlinux.org/kennel-bin.git
   cp desktop/packaging/aur/kennel-bin/PKGBUILD kennel-bin/
   cd kennel-bin
   makepkg --printsrcinfo > .SRCINFO   # trust this over the generated one
   makepkg -si && namcap PKGBUILD *.pkg.tar.zst
   git add PKGBUILD .SRCINFO && git commit -m "Update to X.Y.Z" && git push
   ```

   Off Arch, `desktop/packaging/aur/srcinfo.sh` writes a `.SRCINFO` from a
   PKGBUILD the same way.
