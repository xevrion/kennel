Kennel
======

Named tabs for your Claude Code, Codex and shell sessions. Every tab runs
the real Claude Code, Codex CLI or your shell, and comes back after a
restart.

Install (no sudo, nothing outside your home folder):

    ./install.sh

Then open Kennel from your app menu. To remove it again:

    ./uninstall.sh

Needs: Linux on x86_64, a Vulkan capable GPU driver (most are), and claude
and/or codex installed if you want those tabs. Your tabs are kept in
~/.local/state/kennel.

Keys: Alt+N new tab, Alt+G open a session, Alt+J / Alt+K switch tabs,
Ctrl+Shift+N new folder, Ctrl+, settings, Alt+/ every key.
