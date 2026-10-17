## What this changes

<!-- One or two sentences. Link the issue if there is one. -->

## Why

<!-- What problem it solves for someone running agents in kennel. -->

## Verification

<!--
How you know it works. For anything visual, include a screenshot.
For anything touching tabs.json or desktop.json, say how an older file still loads.
-->

- [ ] `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and
      `cargo test --workspace` pass, run from `desktop/`
- [ ] Nothing new writes to `~/.claude` or `~/.codex`, reads a login token, or opens a network
      connection
- [ ] `desktop/README.md` and the in-app key list (`alt+/`) cover anything you can see or press
- [ ] Screenshot attached, if anything visual changed
