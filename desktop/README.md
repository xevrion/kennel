# kennel desktop

kennel as a native desktop app. It is the same sidebar of named tabs as the TUI, each one running the real `claude`, `codex` or your shell, and it draws them with [GPUI](https://www.gpui.rs), the GPU UI framework Zed is built on. There is no browser engine inside: the terminal is emulated by `alacritty_terminal` and painted on the GPU. Keyboard and mouse both work.

## Install

`packaging/install.sh` builds the app and installs it for your user, with an icon and an app menu entry: `~/.local/bin/kennel-desktop`, `~/.local/share/applications/kennel.desktop` and the icon in `~/.local/share/icons/hicolor`. No sudo. `packaging/uninstall.sh` takes it out again and leaves your tabs alone.

To hand it to someone without Rust, `packaging/package.sh` makes `dist/kennel-desktop-<version>-linux-x86_64.tar.gz`: they unpack it and run `./install.sh`. The script prints the oldest glibc the build runs on (2.39 when built on Fedora 43, so Ubuntu 24.04 and newer).

## Run

The app needs Rust 1.95 or newer. `rust-toolchain.toml` in this folder picks it, so build from here:

```sh
cd desktop
cargo run -p kennel-desktop            # new tabs start in the current folder
cargo run -p kennel-desktop -- ~/Coding
```

A plain `cargo build` at the repository root still builds only the TUI. Linux only for now.

## Keys

| key | |
|---|---|
| `alt+n`, `ctrl+shift+t` | new tab |
| `alt+g`, `ctrl+shift+p` | open an existing session |
| `ctrl+shift+k` | go to a tab or folder: type a few letters of its name, folder or path |
| `alt+j` / `alt+k`, `ctrl+tab` / `ctrl+shift+tab` | next / previous tab |
| `ctrl+1` … `ctrl+9` | jump to a tab (`ctrl+9` is the last one) |
| `alt+shift+j` / `alt+shift+k` | move the tab down / up |
| `alt+e`, or double-click the name | rename the tab |
| `alt+z` | sleep the tab |
| `enter` | wake a sleeping tab |
| `alt+w`, `ctrl+shift+w`, or middle-click the row | close the tab |
| `alt+s` | show or hide the sidebar |
| `shift+pgup` / `shift+pgdn`, or the wheel | scroll back |
| `ctrl+shift+f` | find in the tab's scrollback: `enter` / `shift+enter` (or `up` / `down`) for the older / newer match, `esc` to close |
| `ctrl+shift+c` / `ctrl+shift+v` | copy / paste |
| `alt+/` | all keys |
| `alt+q` | quit |

Everything else goes to the program in the tab. Right-click a tab for its menu, drag a tab to reorder, and drag the divider to resize the sidebar. Selecting text copies it to the primary selection, and middle-click pastes it. In programs that use the mouse, hold shift to select.

## Shared with the TUI

The desktop app and the TUI read and write the same `~/.local/state/kennel/tabs.json`, so your tabs, names and sessions are the same in both. Only one of them runs at a time: opening the desktop app again brings its open window to the front (on niri this needs `honor-xdg-activation-with-invalid-serial` in its `debug` section, the same goes for clicking a notification), and otherwise whichever starts second says kennel is already running and changes nothing. The window size and sidebar width live next to it in `desktop.json`.
