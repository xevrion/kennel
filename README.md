# kennel

kennel keeps your Claude Code, Codex and shell sessions in one terminal window, as a sidebar of named tabs. Each tab runs the real `claude` or `codex` exactly as it ships, and every tab comes back where you left it after a crash or a reboot.

I built it because after every restart I was opening fifteen terminal tabs, `cd`-ing into each project, typing `claude --resume`, and scrolling a picker trying to remember which session was which. kennel remembers that for you: which session lives in which folder, and what you called it.

## Install

```sh
cargo install --path .
```

Linux only for now. It needs `claude` and/or `codex` on your `PATH`.

## Use

```sh
kennel            # new tabs start in the current folder
kennel ~/Coding   # or somewhere else
```

The first time, the window is empty. Press `alt+n` to open a tab in a folder, or `alt+g` to pick any Claude or Codex session you already have on disk, including ones you started in another terminal. There's no import step and no date limit; kennel just runs `claude --resume <id>` in the right folder.

| key | |
|---|---|
| `alt+n` | new tab |
| `alt+g` | open an existing session |
| `alt+j` / `alt+k` | next / previous tab |
| `alt+shift+j` / `alt+shift+k` | move the tab down / up |
| `alt+e` | rename the tab |
| `alt+z` | sleep the tab (stops the agent, keeps the tab) |
| `alt+w` | close the tab |
| `alt+s` | show or hide the sidebar |
| `shift+pgup` / `shift+pgdn` | scroll back |
| `enter` | wake a sleeping tab |
| `alt+/` | all keys |
| `alt+q` | quit |

Everything else goes straight to the program in the tab, so Claude's and Codex's own shortcuts keep working. kennel avoids `alt+1`…`alt+9` because Ghostty uses them to switch its own tabs, and it leaves `alt+o`, `alt+r`, `alt+p`, `alt+t` and `alt+up/down` to Claude and Codex.

## How it works

kennel stores four things per tab in `~/.local/state/kennel/tabs.json`: an optional name, the folder, the program, and the session id. It writes that file on every change, so a crash or `kill -9` loses nothing.

When kennel starts, every tab comes back asleep and only the one you were on starts. The others wake when you press enter on them, so restoring fifteen tabs costs nothing until you use them. Waking a Claude tab runs `claude --resume <id>`; if you ran `/clear` in it, kennel follows Claude's own pointer to the newest session. Codex tabs run `codex resume <id>`.

A tab shows the name you gave it with `alt+e`. If you never named it, it shows the session's own title (Claude's `/rename` or auto title, or your first Codex prompt), and before there is one, the folder name. Renaming to an empty name brings the session's title back. A kennel name never changes anything inside Claude or Codex.

The sidebar dot tells you what each tab is doing: green when it's running, a spinner while the agent works, yellow when it's waiting on you, hollow when asleep, and a cross when it exited. When an agent finishes while you're looking at another tab, its name turns bold until you go back to it.

kennel never deletes a transcript. Closing a tab only forgets the tab; the session stays on disk and `alt+g` opens it again.

## Notes

- kennel captures the mouse so you can click tabs, so selecting text needs shift+drag, like most terminal apps.
- Only one kennel runs at a time, since two would fight over `tabs.json`.
- Colors come from your terminal's theme. kennel never picks its own RGB values.

## License

MIT
