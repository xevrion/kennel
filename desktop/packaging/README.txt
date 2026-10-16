kennel desktop
==============

Named tabs for your Claude Code, Codex and shell sessions. Every tab runs
the real claude, codex or shell, and comes back after a restart.

Install (no sudo, nothing outside your home folder):

    ./install.sh

Then open "kennel" from your app menu. To remove it again:

    ./uninstall.sh

Needs: Linux on x86_64, a Vulkan capable GPU driver (most are), and claude
and/or codex installed if you want those tabs. Your tabs are kept in
~/.local/state/kennel.

Keys: alt+n new tab, alt+g open a session, alt+j / alt+k switch tabs,
ctrl+shift+n new folder, ctrl+, settings, alt+/ every key.
