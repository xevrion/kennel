# kennel for Homebrew

[kennel](https://github.com/xevrion/kennel) keeps every coding agent you run
in one window: named tabs for Claude Code, Codex and your shells, resumed
after every restart.

## Install

On macOS (Apple silicon and Intel, macOS 12 or later):

```sh
brew install --cask xevrion/tap/kennel
```

This puts `kennel.app` in your Applications folder and `kennel-desktop` on
your PATH. kennel is not signed with an Apple Developer ID or notarized yet,
so the cask removes macOS's quarantine mark from the app it installed, after
Homebrew has checked the download's SHA-256; without that, macOS refuses to
open it.

On Linux (x86_64):

```sh
brew install --formula xevrion/tap/kennel
```

This installs `kennel-desktop`, its launcher and its icons into Homebrew's
folders. It uses your system's own graphics libraries (libxcb, libxkbcommon,
Wayland, Vulkan), which every Linux desktop has. Your desktop's app menu
doesn't look in Homebrew's folders; `brew info xevrion/tap/kennel` prints
the two links that put kennel there.

## Update

```sh
brew upgrade --cask kennel   # macOS
brew upgrade kennel          # Linux
```

If kennel was open, quit it and open it again to use the new version.

## Uninstall

```sh
brew uninstall --cask kennel      # macOS
brew uninstall --formula kennel   # Linux
```

Your tabs and settings stay in kennel's state folder
(`~/Library/Application Support/kennel` on macOS, `~/.local/state/kennel` on
Linux), and no Claude or Codex session is ever touched. On macOS,
`brew uninstall --cask --zap kennel` also deletes that folder.

## For the maintainer

The cask and formula here are copied from `desktop/packaging/homebrew/` in
the kennel repository, where `update.sh` sets their version and SHA-256s
from each release's `SHA256SUMS`. Change them there, not here.
