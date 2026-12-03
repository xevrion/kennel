# Contributing to Kennel

Thanks for wanting to help. Kennel stays small on purpose, so the best
contributions fix something that bothers you every day: a bug, a rough edge,
a missing key, an agent CLI Kennel doesn't know yet. Read “What Kennel is not”
in [TODO.md](TODO.md) before proposing a bigger feature.

- [Your first pull request](#your-first-pull-request)
- [Building](#building) on Linux, macOS and Windows
- [Checks](#checks) every pull request passes
- [Common changes](#common-changes): an agent preset, a theme, a key, a setting
- [Testing without a screen](#testing-without-a-screen)
- [Using AI tools](#using-ai-tools)
- [Pull requests and review](#pull-requests-and-review)
- [License](#license)

[AGENTS.md](AGENTS.md) has the layout of the code, the rules and the things
that bite. It is written for coding agents and is just as useful to people:
read it before your first change.

## Your First Pull Request

1. **Find or open an issue.** Issues labelled
   [good first issue](https://github.com/xevrion/kennel/labels/good%20first%20issue)
   are small and well described. For anything that isn't a plain bug fix,
   open an issue first and agree on the shape before writing it, so nobody's
   work goes unused.
2. **Say you're on it.** Comment on the issue so two people don't do the
   same work. If you stop, say so, and someone else can pick it up.
3. **Fork, branch and build** (below). One issue per pull request, as small
   as it can be. A draft pull request early is welcome when you want a look
   at the direction.
4. **Run the checks** (`scripts/check.sh`), use the thing you changed in the
   real app, and open the pull request with the template filled in.

## Building

The desktop app is Rust (1.95, pinned in `desktop/rust-toolchain.toml`;
[rustup](https://rustup.rs) installs it by itself the first time) on
[GPUI](https://www.gpui.rs). Always build it from `desktop/`:

```sh
cd desktop
cargo run                                    # the app, debug build
KENNEL_STATE_DIR=/tmp/kennel-test cargo run  # without touching your own tabs
cargo test --workspace                       # desktop and core tests
cargo build --profile desktop                # the optimized build
```

Use `KENNEL_STATE_DIR` whenever you try a change, so your own tabs and
settings stay as they are. For anything that reads sessions, also point
`HOME`, `CLAUDE_CONFIG_DIR` and `CODEX_HOME` at a test folder.

To see where startup goes, `KENNEL_PROFILE_START=1` prints how long each
step before the first frame took, in milliseconds, to stderr, and quits
before any window opens (on a Mac without a Dock icon either). Use it with
a release build and a throwaway state folder; it stops before the window,
so the window and the first tab are not in its total.

### Linux

GPUI needs a few system libraries. On Ubuntu or Debian:

```sh
sudo apt install pkg-config libfontconfig-dev libfreetype-dev libxkbcommon-dev \
  libxkbcommon-x11-dev libwayland-dev libvulkan-dev libx11-xcb-dev libxcb1-dev
```

On Fedora:

```sh
sudo dnf install pkgconf fontconfig-devel freetype-devel libxkbcommon-devel \
  libxkbcommon-x11-devel wayland-devel vulkan-loader-devel libxcb-devel
```

On Arch: `sudo pacman -S fontconfig freetype2 libxkbcommon libxkbcommon-x11
wayland vulkan-icd-loader libxcb`.

### macOS

Install Apple's command line tools (`xcode-select --install`) and Rust, then:

```sh
cd desktop
cargo run --features mac-test
```

`mac-test` has GPUI compile its Metal shaders when the app starts, so you
don't need full Xcode. `desktop/packaging/macos/build.sh --open` builds and
opens a `Kennel.app` the same way, signed with the Developer ID in your
keychain if there is one, or ad hoc (`KENNEL_SIGN_IDENTITY=-` asks for ad hoc). The macOS version is new: if something
doesn't build or run, open an issue with what happened.

### Windows

Install [Rust](https://rustup.rs) with its default MSVC toolchain and the
Visual Studio Build Tools with “Desktop development with C++” (it brings the
Windows SDK: GPUI compiles its shaders with the SDK's `fxc.exe` at build
time; set `GPUI_FXC_PATH` if it isn't found). Then, in PowerShell:

```powershell
cd desktop
cargo run
```

Building on Windows itself is newer than the cross-build below; if a step
here doesn't work, open an issue with what happened.

### Checking Windows and macOS from Linux

You can lint and build for the other systems without leaving Linux. The
scripts write only under `~/.cache` (`KENNEL_WINDOWS_DIR` and
`KENNEL_MACOS_CHECK_DIR` move that):

- `desktop/packaging/windows/build.sh` cross-compiles `kennel-desktop.exe`
  with [cargo-xwin](https://github.com/rust-cross/cargo-xwin) into a folder
  you can copy to a Windows PC (run `run.bat` there), and `build.sh clippy`
  lints the Windows code. Setup: `rustup target add x86_64-pc-windows-msvc
  --toolchain 1.95.0`, `cargo install cargo-xwin`, and clang, lld and llvm
  from your distro.
- `scripts/check-macos.sh` runs `cargo check` for Apple silicon, and
  `check-macos.sh clippy` lints it. Setup: `rustup target add
  aarch64-apple-darwin --toolchain 1.95.0` and rsync.

Code that differs between systems lives in `src/platform` or
`desktop/src/platform`, never behind a `cfg` anywhere else; the table in
`desktop/src/platform/mod.rs` says what each system does.

## Checks

`scripts/check.sh` runs everything a pull request needs:

- no color or size written out in a call in `desktop/src/ui` (hex and rgb
  colors, `px()` and `rems()` of a number, gpui's steps like `.gap_2()`):
  colors come from `Tokens`, sizes from `style.rs`, and the few exceptions
  are listed in the script with why (`scripts/check.sh --literals` runs
  only this). It doesn't see a size constant a view defines for itself, so
  a new size goes in `style.rs`, not in one
- `cargo fmt --all` and `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`
- the core library's tests again on stable Rust, from the repo root
- the license files (`scripts/licenses.sh --check`) and `cargo deny` when
  it is installed

`scripts/check.sh --all` also lints the Windows and macOS code from Linux,
once their targets are set up as above.

On GitHub, every pull request runs the same checks
(`.github/workflows/ci.yml`): fmt, clippy and the tests on Linux, macOS and
Windows runners, the core library on stable, the license files, `cargo deny`
and the site's lint and build. A first pull request from a fork waits for
the maintainer to approve its run.

Beyond the checks, every pull request keeps these true:

- **Old files still load.** New fields in `tabs.json`, `desktop.json` or
  `keys.json` are optional with defaults, and nothing an older Kennel wrote
  gets thrown away.
- **Other tools' files stay untouched.** Nothing writes to `~/.claude`,
  `~/.codex` or another tool's config, reads a login token, or opens a
  network connection.
- **Docs follow the change.** Anything you can see or press is in
  `desktop/README.md` and the in-app key sheet (`desktop/src/ui/help.rs`),
  and anything new Kennel stores or reads is in [PRIVACY.md](PRIVACY.md).
- **The changelog says it.** A change people will notice gets a line under
  “Unreleased” in [CHANGELOG.md](CHANGELOG.md), written for someone using
  Kennel, not someone reading the code.
- **Licenses stay current.** If `Cargo.lock` changed, run
  `scripts/licenses.sh` to regenerate `THIRD_PARTY_LICENSES.md` and
  `THIRD_PARTY_NOTICES.txt`.

## Common Changes

**Add an agent CLI.** Presets live in `presets()` in `src/agents.rs`. Each
has a comment with the link to the CLI's own docs for the command and its
resume flag. Give a preset a resume command only if those docs say it
continues the latest session *in that folder*, and use long flags only; the
tests check both. Kennel then offers it by itself in the new tab dialog
whenever the command is on the PATH. The [agent CLI request](https://github.com/xevrion/kennel/issues/new?template=agent_preset.yml)
template asks for the same facts.

**Add a theme.** Palettes live in `desktop/src/ui/palettes.rs`; every color
in the app is derived from one (`desktop/src/ui/theme.rs`). The contrast
tests in `theme.rs` must pass for your palette, and the theme count in the
README and the site changes with it.

**Add or change a key.** Every key Kennel binds is an entry in
`desktop/src/keys.rs` with an id and its default on Linux, macOS and
Windows (Windows keeps off `Alt`, which other apps take system-wide). The UI
shows a key with `keys::first("id")`, never a written-out label, so a key
someone changed in settings shows everywhere. Add it to the key sheet in
`help.rs` and to `desktop/README.md`.

**Add a setting.** Preferences live in `desktop/src/prefs.rs` (saved in
`desktop.json`, so a new field is optional with a default) and appear in
`desktop/src/ui/settings.rs`. Settings search finds rows by their words.

**Change how something looks.** Colors come from `Tokens`, sizes from
`desktop/src/ui/style.rs`, shared pieces from `desktop/src/ui/controls.rs`.
Nothing is hard-coded. Check every theme and interface sizes from 80% to
150%, and include a screenshot in the pull request.

**UI copy** is short and concrete. What you click or pick is in Title Case
(menu items, buttons, page and dialog titles: “New Tab…”, “Keep Copy”), and
everything else is a sentence (“Keep agents running when the window is
closed”). The name is “Kennel”, with a capital, and agents go by their
vendors' names (Claude, Codex, OpenCode). Keys read as each system writes
them: `Alt+G` on Linux, `⌘O` on a Mac. The style rules in
[AGENTS.md](AGENTS.md#style) have the rest.

## Testing Without a Screen

Debug builds read `KENNEL_DEMO`, a comma-separated list of steps from
`desktop/src/ui/demo.rs` (for example `picker,query=api` or
`theme=nord,settings`) that drive the app the way keys would. With a
headless compositor (`weston --backend=headless`) and a test state folder,
that gives repeatable screenshots of any surface, and it is how changes are
checked here. `KENNEL_SLOW=10` plays motion ten times slower. Add a step
when your change needs one.

## Using AI Tools

Kennel is built with coding agents, inside Kennel, so they are welcome here.
Most agents read [AGENTS.md](AGENTS.md) by themselves (Claude Code reads it
through `CLAUDE.md`); point yours at it if it doesn't. Whatever wrote the
code, you are the author, and three things are asked of you:

- **You understand every line you submit.** If you can't explain what a
  change does and how it fits the code around it, it isn't ready.
- **You ran it.** Tests passing is the start: open the app and use the thing
  you changed. Say in the pull request which agent you used, if any.
- **You wrote the words.** Issues, pull request descriptions and review
  replies are in your own words, short and to the point. A pasted wall of
  generated text takes longer to read than it took to make.

Pull requests that look generated and unchecked (changes nobody asked for,
invented APIs, tests that don't run, descriptions that don't match the diff)
get closed with a short note, so the review time goes to the ones that are
ready. Don't open many pull requests at once from an agent; one good one
gets merged faster than five rushed ones.

## Pull Requests and Review

- **Small and focused.** One issue, one pull request. Unrelated cleanups go
  in their own.
- **Commit messages are one line** that says what changed for the person
  using Kennel, for example “Toasts pause while the window is in the
  background”. No body needed.
- **Review.** The maintainer reviews every pull request and replies as soon
  as possible. You may be asked for changes; push them to the same branch. Once
  it's ready it is squash-merged, with your name kept as the author.
- **Not every idea lands.** Kennel says no to things that would make it
  bigger without making its core better. That isn't a judgment on your work,
  and the reason will be said.
- **Credit.** Every contributor is thanked in the release notes of the
  release their change ships in.

Be kind, in issues and reviews alike: the [code of conduct](CODE_OF_CONDUCT.md)
applies everywhere in the project. Questions go to
[Discussions](https://github.com/xevrion/kennel/discussions); security
problems go privately, as [SECURITY.md](SECURITY.md) says.

## Labels

The labels issues and pull requests carry are listed in
[.github/labels.yml](.github/labels.yml), with their colors and what each
means. GitHub doesn't read that file, so the maintainer creates or updates
them from it with the GitHub CLI, from the repository's root:

```sh
awk -F': ' '/^- name:/{n=$2} /^  color:/{c=$2}
  /^  description:/{d=substr($0, index($0, $2)); printf "%s\t%s\t%s\n", n, c, d}' \
  .github/labels.yml |
while IFS="$(printf '\t')" read -r name color desc; do
    gh label create "$name" --color "$color" --description "$desc" --force
done
```

`--force` updates a label that already exists, so running it again after
changing the file is safe. A label taken out of the file stays on GitHub
until it is removed there (`gh label delete NAME`).

## License

Kennel is MIT licensed, and so is what you contribute: opening a pull
request means you wrote the change or have the right to submit it, and that
it can be shared under the [MIT license](LICENSE) like the rest of Kennel.
You keep the copyright to your contribution.

## Releasing

For the maintainer: how versions work is in AGENTS.md (“Versions and
releases”), and the commands are in [docs/RELEASING.md](docs/RELEASING.md).
