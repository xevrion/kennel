## What this changes

<!-- One or two sentences. Link the issue if there is one. -->

## Why

<!-- What problem it solves for someone running agents in kennel. -->

## Verification

<!--
How you know it works. For anything visual, include a screenshot.
For anything touching tabs.json or desktop.json, say how an older file still loads.
-->

## Checklist

From [CONTRIBUTING.md](https://github.com/xevrion/kennel/blob/main/CONTRIBUTING.md#before-you-open-a-pull-request):

- [ ] `scripts/check.sh` passes (formatting, clippy, tests, the terminal UI, the license files),
      and `scripts/check.sh --all` too if you changed code that differs between systems
- [ ] I used the change in the real app, on: <!-- Linux, macOS, Windows -->
- [ ] If `Cargo.lock` changed, `scripts/licenses.sh` regenerated `THIRD_PARTY_LICENSES.md` and
      `THIRD_PARTY_NOTICES.txt`
- [ ] Old state files still load: new fields in `tabs.json` or `desktop.json` are optional, and
      nothing an older kennel wrote gets thrown away
- [ ] Nothing new writes to `~/.claude`, `~/.codex` or another tool's config, reads a login
      token, or opens a network connection
- [ ] `desktop/README.md` and the in-app key list (`alt+/`) cover anything you can see or press
- [ ] A change people will notice has a line under "Unreleased" in `CHANGELOG.md`
- [ ] Comments say why, in plain words, and commit messages are one line
- [ ] If an agent helped, I understand every line, ran the change myself, and wrote this
      description myself. Agent used: <!-- none, or which one -->
- [ ] Screenshot attached, if anything visual changed

## Contributor agreement

- [ ] I agree to the [contributor agreement](https://github.com/xevrion/kennel/blob/main/CONTRIBUTING.md#contributor-agreement): I wrote
      this or have the right to submit it, and I grant Yash Bavadiya the license it describes.
      I keep the copyright to my contribution.
