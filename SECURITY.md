# Security

kennel runs your agent CLIs in terminals on your own machine. It keeps its
state in `~/.local/state/kennel` (or `$KENNEL_STATE_DIR`), talks to its own
running copy over a unix socket in that folder, and sends desktop
notifications over D-Bus. It does not read login tokens, does not write to
`~/.claude` or `~/.codex`, and its own code opens no network connections.

If you find a way around any of that, or anything else that puts users at
risk, please report it privately through GitHub's "Report a vulnerability"
button on the Security tab of this repository instead of opening a public
issue. You'll get an answer within a few days, and credit in the fix if you
want it.

Only the latest release is supported.
