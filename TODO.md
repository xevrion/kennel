# Kennel TODO

What to build next, roughly in order, and ideas worth keeping. Tick things off
as they land; move a line to "done" with its commit.

## Direction

Kennel is the home for your agent sessions: every Claude Code and Codex
session you have ever run, in one native window, private and light on a
laptop. New work should make that history more useful, not add a terminal
multiplexer, a team cloud or a task board. The work for it is wave B of the
roadmap, after the launch checklist.

## Headline features

The three features Kennel is built around. Each stands on what Kennel already
has: it reads every Claude Code and Codex session on the computer, from any
terminal and any date, runs the real CLIs and resumes them by exact id. The
README, the site, llms.txt and the link preview describe them only once they
are built and tested.

The three:

1. **Undo anything an agent did** (L): `rm -rf`, `git reset --hard`, a file
   overwritten or emptied, by any agent or command, not only the agent's own
   edits. Before an agent tab's agent runs, and as it starts working,
   Kennel takes a private snapshot of that tab's folder (Kennel's own
   content-addressed store in its state folder, `src/snapshots/`, not a git
   repository: tracked and untracked files, .gitignore respected, big files
   skipped, deduplicated, old snapshots pruned, a size cap). Built
   2026-10-20 and tested on Linux against the test bar below
   (`src/snapshots/tests.rs`, "Undo's tests" in AGENTS.md), case-only
   renames on a Linux folder that ignores case too; the separate review
   that tried to break it ran the same day and its fixes are in. Merged
   2026-10-21 (e928285, 4f751c8); the timeline, its preview, a restore and
   the toast's Undo, and Settings › Undo checked in screenshots of the
   merged build at 100% and 150%. Left: a tester on Windows and macOS
   (TESTING.md 31 to 33, case-only renames there above all; NTFS change
   times, symlinks without developer mode, macOS NFC and NFD names); a
   symlink swapped in on purpose during a restore; the 100k-file numbers
   measured by someone other than the builder. The wait for the first copy:
   its pane on a real screen (KENNEL_DEMO `hold`, `hold=long`,
   `hold-start`), with what it says behind another folder's copy, before
   the README describes it; a held `enter` and "Start now" in a real
   window, X11's repeats; in a real window, that waking a waiting tab
   again, opening its session from the library or picking it from a toast
   leaves it waiting, and that the agent gets the keys only if they were
   still on the waiting pane (start and wake in ui/tabs.rs have no test
   of their own); `in_background` built and its test run on Linux, and
   built for Windows (`scripts/check.sh --all`,
   `desktop/packaging/windows/build.sh clippy`), then the full disk and
   case-blind undo tests on Linux; a copy already running in the
   background when a tab starts to wait behind it stays there until it
   ends. The window's wiring for it (the keystroke interceptor, the key up
   listener, running what undo clears, sleep going through
   Tab::put_to_sleep, a "Continue in…" tab starting through start) is held
   only by a test that reads the source, since
   no test here can open a gpui window; the decisions behind it are undo's
   and app.rs's, and each of the four lines a review broke by hand now
   fails a test. So do the three a second review broke: a new session that
   slept or was left waiting at quit wakes new with its task
   (Kennel::starting, undo::begin, start in ui/tabs.rs only hands one's
   answer to the other), and a tab starts at once when undo's thread never
   started. On a Windows PC: a "Continue in…" tab whose brief cmd would
   change waits for its first copy, is put to sleep and woken, and types
   its brief once, into the new session (place_task in ui/task.rs,
   put_to_sleep in ui/tabs.rs). Also left: whether gpui's keystroke interceptor sees key
   repeats on a real keyboard; Mac numbers for undo's first and later
   copies, measured on a project that can be named (the README gives only
   Linux's now: the Mac ones came from a project nobody can name); and
   whether `kennel-desktop tabs` and `events` should call a tab waiting for
   its first copy something of its own: it says `awake` now, which the
   README's field table says. Not from undo:
   with `CLAUDE_CONFIG_DIR` and `CODEX_HOME` pointed at empty folders,
   three `app::tests` about finding Claude and Codex sessions fail; they
   should make their own.
   A timeline per tab says what changed
   since each snapshot; restore one file, a folder or everything, and the
   restore can be undone too. Precise "take back only this agent's edits"
   uses the engine below. It covers shell commands too, not only the agent's
   own edits, with nothing to install. Honest limits: only files under the
   tab's folder, not databases or anything outside it.
2. **Every line remembers why** (M): point at a line and Kennel opens the
   exact session that wrote it, with its memory, so you can ask the agent
   why. See "Ask the agent that wrote it" below. Built and merged
   2026-10-20 (54a40b8, the engine and `why`; e4a9383, Who wrote this?),
   reviewed by a separate pass and fixed. Checked against real histories on
   this machine: 5,306 exact and 429 likely answers across 7 files matched
   the transcripts' latest edit to that line, one flagged line checked by
   hand (Kennel was right), 8 lines not resolved. Left: a hand-checked
   sample of lines whose author is known, Codex patches in it, and how a
   real Claude or Codex takes the question typed in 1.5 s after waking (a
   startup menu could catch it).
3. **Which agent is eating your limit, with a brake** (M): every Claude
   and Codex tab shows its share of your 5-hour and weekly use (from the
   token counts in its session file, laid over the account's use Claude
   reports), so the tab burning it is obvious. Set a brake per tab or for while you're away
   ("stop at 20% of my window", "nothing over 50% overnight"): Kennel stops
   that tab (esc, then sleep, resumable) before it drains the account.
   Built 2026-10-20, merged a4cb198 (`src/share.rs`, `desktop/src/brake.rs`,
   `desktop/src/ui/brake.rs`): shares on rows and in the popover, a brake
   per tab and one for while you're away. On Linux it meets the brake's test
   bar against fake Claude and Codex CLIs burning tokens on a schedule
   (trips at its share every run, never below, an agent ignoring esc is
   slept, waking resumes the exact session, the away brake waits for away).
   Reviewed 2026-10-20 by a separate pass that tried to break it, and fixed:
   an agent going back to work by itself after the esc (a loop, a scheduled
   task) ran on unbraked, a tab moved to a new session by /clear lost what
   it had used, a fork read before its original took the original's turns,
   a system bus that never answered stopped every brake, and a bad
   `away_after` reset every setting.
   Left: Windows and macOS testers, a real Claude and Codex run (esc as
   their stop key is from their own UIs, not tried here), the screen lock
   on macOS and Windows, a fork that copied all of its original (both
   start at the same call, so the first read keeps the turns), and a Codex
   tab's sessions from before Kennel last started, which are not counted
   (a Claude tab's are, from Claude's continued-in records).
   It looks ahead since 2026-11-15 (`src/calls.rs`, `brake::Pace`): the
   meter and the popover say when the 5-hour window runs out at the pace
   the account's percentage grew at in the last 15 minutes (shown only,
   never acted on), and two settings, off by default, go through the same
   esc-then-sleep stop: a reserve that stops background tabs once the
   account has used all but 10, 20 or 30% of the window, never the tab
   you're in, and a loop stop for the same call failing the same way (but
   for digits) in 8 turns in a row with nothing between, never one that
   sleeps first. Tested on this Mac against hand-written Claude and Codex
   transcripts (a fix between failing runs, polling that works, polling
   that keeps failing with a sleep or a changing answer, timings that
   differ, tweaked commands, parallel calls, your prompt, esc's note and
   Codex's turn_aborted between tries, subagent lines, a cut tail, a
   rewritten file). Not yet done, so neither stop counts as done: both
   run end to end against a fake agent that burns tokens on a script, as
   the bar above asks, and against a real Claude and Codex (the loop stop
   above all, since a false stop costs a turn); Codex's tool output and
   turn_aborted formats checked against real rollouts (none on this Mac);
   an agent polling without sleeping that gets the same failure each time
   (it still counts as a loop); a Claude subagent stuck in a loop (not
   looked at); the forecast checked against a real window running out; and
   the meter tint, tooltip, popover line and settings rows seen on a
   screen; and a braked tab that starts working while only slower reads
   run being read within a second in the app (only the choice of which
   read loop wins, `sooner`, is tested). A running tab that resumes a
   session another tab ran earlier in the window takes all of that
   session's spend, so its share and its own brake include tokens the
   other tab spent; splitting a session's spend by who ran it when is
   not done.

The line for all of it: **Kennel knows what every agent did, and can take
it back.**

**The test bar for these three.** People will trust their work and their
money to them, so none is called done until all of this passes, on Linux for
real and on Windows and macOS by a tester:
- Undo is tested by doing the damage for real, in throwaway repos under a
  fake HOME: `rm -rf` of a folder, `git reset --hard`, `git checkout .`,
  `git clean -fdx`, a file emptied with `>`, a file overwritten, renamed,
  made read-only, replaced by a symlink; binary files, files with spaces and
  unicode in their names, a 2 GB file (skipped, and the UI says so), a repo
  with 100k files (time and disk measured), a folder that is not a git repo,
  nested repos and worktrees, case-only renames (macOS and Windows folders
  ignore case).
- Restoring never destroys anything: a file changed after the snapshot is
  kept as a copy before it is replaced, a restore can itself be undone, and
  the preview shows exactly what will change. A property test replays random
  sequences of edits, deletes and restores and checks no content is ever
  lost.
- Crash safety: Kennel killed in the middle of a snapshot or a restore
  leaves the store readable and the project untouched or fully restored,
  never half. A full disk fails the snapshot loudly and never the agent.
- Snapshots never slow an agent down (taken off the main thread, measured
  per snapshot on a big repo) and stay inside their size cap.
- Why: matched against real histories on this machine with a hand-checked
  sample (lines whose author is known); wrong answers are worse than
  "unknown", so a low confidence says unknown. Codex patches and Claude
  subagent edits both checked.
- The brake: tested with a fake agent that burns tokens on a script, so the
  stop happens at the set share every time, never kills a tab that is under
  it, and the stopped tab resumes its exact session.
- After each is built, a separate review tries to break it (data loss first,
  then wrong answers, then speed), and what it finds is fixed before merge.

The supporting features below stand on the same engine.

- [x] **The engine** (54a40b8): from the transcripts, read-only and in
      memory, which session made which edit to which file, with the prompt
      behind it, for Claude Code (Edit, MultiEdit, Write, subagents) and
      Codex (apply_patch); line origins with a confidence; fast on hundreds
      of MB of history. `kennel-desktop why <file>:<line>` prints it,
      `--open` wakes that session, `--json` for editors.
- [x] **Ask the agent that wrote it** (M, e4a9383): point at a line (a file dropped
      on Kennel, a path in a tab, the command, an editor) and Kennel opens
      the exact session that wrote it, with its memory, so you can ask why.
      Works on code written before Kennel was installed, no hooks.
- [ ] **Take back one agent's work** (M): undo only what one session did to
      your files, keeping the other agents' and your own changes; a preview
      first, hunks that no longer apply are listed, never touches git
      history, and the take back can itself be undone.
- [ ] **Two agents, one folder** (M): when two tabs' sessions edit the same
      file, both rows say so at once, with which file and which tab. Claude
      logs an edit 40 to 100 ms after making it (measured 2026-10-19), so
      this flags the overlap right after it happens, before anyone commits
      the other agent's half-done work, without needing a worktree per agent.
- [ ] **Commit by who did it** (M): your uncommitted changes sorted by the
      session that made them (and "you" for the rest), one commit per
      session with its prompt as the draft message, from what the sessions
      recorded rather than a guess. Built (`src/commits.rs`, `kennel-desktop
      commits`, "Commit by session" in "Who wrote this?") and tested on a
      Mac against throwaway repositories with hand-written sessions. Left:
      the page looked at on a screen, editing a message before committing,
      Linux and Windows (on Windows the confirm needs a console stdin), a
      sample of real histories checked by hand, and a separate review that
      tries to break it.
- [ ] Then: the three features in README.md, the site's hero and FAQ,
      llms.txt and the link preview image, with a short demo of each. The words
      are in (2026-10-21: the README's "Undo, ask, brake", the site's hero, a new
      section 01 and three FAQ answers, llms.txt, the link card); the short demo
      of each and the new hero screenshot are left.

## Launch checklist

The repo goes public when every box here is ticked.

**Signed Mac builds**: the 0.1.0 Kennel.app is ad hoc signed, so every
download meets "Apple could not verify Kennel.app" with only Done and Move to
Bin.
- [x] Local builds: `build.sh` signs with the keychain's Developer ID
      Application identity under the hardened runtime (no entitlements
      needed; the window and its runtime-compiled Metal shaders came up
      under it on a Mac, 2026-12-03), ad hoc without one, and
      `KENNEL_SIGN_IDENTITY` overrides it.
- [x] release.yml's macos job imports the certificate into a keychain of its
      own, signs, notarizes the zip with notarytool, staples the app, zips it
      again and checks it with `stapler validate` and `spctl -a -vv`, when
      its secrets are set; without them it signs ad hoc with a warning.
- [x] The owner adds the secrets and variable in docs/RELEASING.md ("Signing
      the Mac build") to github.com/xevrion/kennel, and a dry run of the
      release workflow comes back notarized (run 47674284528, 2026-12-06;
      0.2.0 is the first notarized release).
- [x] Once a notarized release is out: the site's download copy
      (`site/components/download/download.tsx`, "Not signed yet" and "how to
      open it" for macOS, and `site/components/hero/cta.tsx`), the README's
      "Unsigned builds" for macOS, and the Homebrew cask's quarantine
      postflight and caveat (`desktop/packaging/homebrew/`) go.
- [ ] Try a Developer ID build's shell and agent tabs, notifications and
      the tray by hand under the hardened runtime, on a real install.

**Search engines** (getkennel.dev is verified in Google Search Console as a
Domain property, TXT record, and in Bing Webmaster Tools, CNAME
`a5771adcc0eef5d596e8d8fc5b475b15` to verify.bing.com, both 2026-11-28; keep
both DNS records). Right after the new site is deployed:
- [ ] Submit `https://getkennel.dev/sitemap.xml` in both consoles.
- [ ] Google: URL inspection › request indexing for `/`.
- [ ] IndexNow: the key file `site/public/ba574e39b7f36e4e71912de6d4b5b120.txt`
      ships with the site; ping
      `https://api.indexnow.org/indexnow?url=https://getkennel.dev/&key=ba574e39b7f36e4e71912de6d4b5b120`
      (Bing, Yandex and the rest share it).

**Works on every system, tested by a person**
- [ ] Windows: the basics run on a real PC (tested by the owner, after a first round
      on 2026-10-19 that found Alt+G clashing with another app, everything lowercase and
      notifications not showing, all three in wave C). Left: whether
      notifications show now, and undo, who wrote this and the brake there
      (`TESTING.txt` in the zip).
- [ ] macOS: the basics run on an Apple silicon Mac (the owner uses it daily). Left:
      notifications from Kennel.app, the menu bar in depth, undo, the brake and why
      there, and an Intel Mac.
- [ ] Linux: the leftovers below that need the real screen (drag and drop on Wayland,
      a notification click raising the window, the awake-count popover).
- [ ] **A full soak on Linux and macOS** (S): `scripts/soak.sh` for 8 hours with 10
      stand-in tabs and the window in the background, on each, and fix what it finds
      (suspects: screens.rs and images.rs caches, find hits, the search index,
      scrollback, sleep freeing its grid). Only the self-test and the dry run have run
      (macOS, 2026-11-15); the script's Linux side has never run. The chart and the
      numbers go in the README once both pass. On the Mac, check that the Kennel it
      starts from a terminal keeps the stand-ins first on its `PATH` (it is given the
      terminal so it skips the login shell's), and that the warning shows without one.
- [ ] Plain clicks on links on a real screen on each system: in a shell and in a Claude
      tab that takes the mouse, hovering a URL, an OSC 8 link and `src/foo.rs:3` shows
      the underline and the hand with no key held, a click opens it once, a press that
      drags selects (or reaches the program, with no drag reports before its press)
      and opens nothing, a double click on a link opens it once and then selects the
      word in a shell, `⌘-click` (`ctrl+click`) still opens, and Settings › "Open links
      with a plain click" off brings back the key. In vim with `mouse=a` and in tmux in
      a shell tab, a plain click on a URL or `src/foo.rs:3` moves the cursor or picks
      the pane and opens nothing. Without a screen only the decisions are tested: the
      press (mouse::plain_press), what a move or release does to a held-back press
      (mouse::LinkPress), and which tabs open on a plain click (spots::plain_opens).
- [ ] Settings › About › Footprint on a real screen on each system: the figures fill in,
      CPU shows after 5 seconds (and "Measuring…", never "Unknown", when the window
      comes back), a tab opened since the last reading says "Reading…", "Copy as
      Markdown" pastes a table, and the card stops redrawing once it is scrolled out
      of view. Windows's CPU time (`cpu_time` in platform/windows/memory.rs) has not
      even been compiled: `desktop/packaging/windows/build.sh clippy` on Linux. Once
      seen, the changelog and both READMEs drop "not tried on a screen yet".
- [ ] Reminders and snooze on a real screen on each system: with a stand-in agent and
      `KENNEL_DEMO='asked=1:git push,remind=0'` (a tab that isn't the open one, or
      with the window in the background), the reminder notification shows
      ("... has waited 0 min: Run git push") and a click lands on the tab; with
      `snooze=0:30` the row says "snoozed till HH:MM", `alt+u` passes it by, no
      notification comes, and the snooze ends on time with nothing ticking at rest
      (`.claude/bench/run.sh`). Check the tab menu's "Snooze" submenu, `s` in the inbox,
      and the settings row. Only the book (attention.rs), the order and the texts are
      tested; nothing has been seen on a screen yet. The Windows key `ctrl+shift+end`
      (every free Ctrl+Shift letter is a recorder's) needs a try on a Windows PC.
- [ ] Watching a tab on a real screen on each system: `KENNEL_DEMO='watch'` for the
      dialog (tab reaches the switch, space flips it, enter saves), then
      `watch=done` in a shell tab and `sleep 2; echo done` there: typed, the echo
      must not count, and the line it prints must give one notification (or a toast
      on the open tab) and an inbox line, and the eye on the row goes. Check the eye with
      a pin beside it, a long name, `watch-keep=error` with a loop printing error
      every second (one notice per 10 s), and nothing ticking at rest
      (`.claude/bench/run.sh`). The matcher, the echo skip and the end of a
      one-time watch (src/watch.rs, src/signs.rs, ui/watch.rs) and the texts are
      tested; nothing has been seen on a screen yet. The Windows key
      `ctrl+shift+f3` and the macOS one `alt+cmd+o` need a try there.

**Ready to install** (how well-run open source desktop and terminal tools ship,
checked 2026-10-20)
- [ ] Release builds on every push of a tag, for five targets: Linux x86_64 and
      aarch64, macOS Apple silicon and Intel, Windows x86_64 (a zip kept together:
      the exe, its shaders and Kennel's own conpty.dll and OpenConsole.exe). Plus
      `.deb`, `.rpm` and the AUR PKGBUILDs on Linux (written, in
      desktop/packaging/aur/). Windows on ARM runs the x86_64 build.
- [ ] A release workflow on GitHub Actions: written (`.github/workflows/release.yml`,
      on a `v*` tag or by hand, Linux, Windows and a universal macOS zip on their own
      runners, a draft release). Run it once the repo is public, when Actions minutes
      are free; tick this once it has.
- [ ] Submit `kennel-bin` and `kennel-git` to the AUR on release day, once the tarball
      `kennel-bin` points at exists.
- [ ] An AppImage and a Nix flake, both from the release's own `.tar.xz`
      (`desktop/packaging/appimage/build.sh`, built by release.yml's Linux job from 0.1.1;
      `flake.nix` with `desktop/packaging/nix/`). install-test builds the AppImage from
      the 0.1.0 tarball and runs it, and builds, runs and profile-installs the flake, all
      green. Still to do: upload a 0.1.0 AppImage (the `linux-packages` workflow run by
      hand with 0.1.0 leaves one) and add it to that release's `SHA256SUMS`, run
      `linux-packages` once for its screenshots, and tick once someone has started each
      on a real screen (the AppImage on two distros, the flake on NixOS).
- [ ] `getkennel.dev/latest.json`: the newest version, its notes, each target's
      download URL and SHA-256. The install scripts and the update check read it.
- [ ] One-line install from the site's own address, each checking the SHA-256 and
      installing for the user without sudo:
      `curl -fsSL https://getkennel.dev/install.sh | sh` (Linux, macOS; puts the app
      where the system expects it: ~/.local with a .desktop entry and icon on Linux,
      ~/Applications/Kennel.app on macOS),
      `powershell -ExecutionPolicy Bypass -c "irm https://getkennel.dev/install.ps1 | iex"`
      (Windows; Start menu shortcut with Kennel's AppUserModelID, see AGENTS.md), and
      `curl.exe -fsSLo install.cmd https://getkennel.dev/install.cmd && install.cmd && del install.cmd`
      for PCs whose security software blocks the PowerShell line. Check whether a
      download made this way escapes the macOS quarantine and the Windows "protected
      your PC" screen for an unsigned build, and say so in the guide.
- [ ] `kennel-desktop update` for direct installs, and a quiet "Kennel 0.2 is out"
      line in settings (the only network request Kennel would make: opt-in, said
      in PRIVACY.md). Package manager installs update through their manager.
- [ ] Two channels: stable and preview (`kennel-desktop channel set preview`), so
      testers get builds early without breaking everyone.
- [x] Package managers: Homebrew (cask for macOS, formula for Linux, in the shared
      `xevrion/homebrew-tap`), Scoop (the shared `xevrion/scoop-bucket`), the Nix flake and
      an AppImage on the release. `.github/workflows/install-test.yml` installs Kennel through
      each, and every one-line install and release file, from the published release and
      checks `kennel-desktop --version`; `live: true` runs the exact README commands against
      the public channels. Green on 2026-11-28. ✅ 2026-11-28
- [ ] winget: the manifests are submitted (microsoft/winget-pkgs#491908, `Xevrion.Kennel`);
      the owner signs Microsoft's CLA on it. Once merged, add `winget install --id
      Xevrion.Kennel -e` back to the README, the site's Windows tab and llms.txt, and run
      install-test with `live: true`. That PR is 0.1.0 (validated, waiting on a
      reviewer as of 2026-12-06); once it's merged, submit
      `desktop/packaging/winget/manifests/x/Xevrion/Kennel/0.2.0` as a version update.
- [ ] AUR: submit kennel-bin once the owner has an AUR account with this machine's key.
- [ ] Check on a real PC whether Scoop's Start menu entry, which has no AppUserModelID,
      shows notifications with Kennel's icon, and whether SmartScreen shows. Later: mise.
- [ ] Uninstall said plainly for each, including that Kennel's own state folder stays
      unless you delete it.
- [ ] Tag `v0.1.0` and publish the release with every file and notes from CHANGELOG.md.
- [ ] Later: signed and notarized macOS builds, a signed Windows exe, so neither
      system warns.

**Looks like Kennel**
- [x] The brand in the desktop app: its fonts and colours (site/BRAND.md), with the
      app's own themes kept as a choice (79f623e: the "Kennel" theme, Funnel Sans).
- [x] A full black dark theme ("dark with full black", asked on 2026-10-19; e19983d,
      "kennel black", right after Kennel in the gallery): true
      #000 behind everything, for OLED screens, in the brand's colours.
- [ ] A new hero screenshot and a short demo video of the restart, for the README and
      the posts.
- [ ] README rewritten around the brand and the new screenshots; the platform badge
      says what each system really is.

**The site**
- [x] Pick the domain, set it as `metadataBase` (getkennel.dev). Set it as the repo's
      website when the repo goes public.
- [x] A real link preview image (1200x630) in the brand.
- [ ] Deploy the full site (`bun run deploy` in site/) on launch day; until then
      getkennel.dev shows only a "coming soon" page. Check that the deleted preview
      deployment no longer serves.
- [ ] On launch day: add the site to Google Search Console and Bing Webmaster Tools,
      submit the sitemap, ping IndexNow.
- [ ] A few guide pages for the searches people make (resume Claude Code after a
      restart, find an old session, run several agents), each one honest and
      first-hand.
- [ ] Later, if it earns its place: texture as a signature (dither, noise or ASCII), for
      example the rain-on-a-window clip in `site/public/media` (see site/MEDIA.md) dithered
      in porchlight and graphite behind one section. A first try with an off-the-shelf
      texture tool looked bad; a small shader of our own, tuned to the brand, is the next
      thing to try.

**Going public**

The steps, the settings and the launch-day order are in docs/GOING-PUBLIC.md.
The files they use are in the tree (2026-11-26); what is left is the owner's
part on GitHub.
- [ ] Decide what to do with the history: keep it, or squash it into one first commit
      (docs/GOING-PUBLIC.md says what each means). Old commits mention other apps by
      name in TODO and bench docs, the first commit and bb4ad29f hold a sample
      tabs.json with real paths from the build machine, and 66 commits on main carry a
      second author identity's email.
- [ ] Delete the remote branches that shouldn't go public (`landing-redesign`, `port/*`,
      `worktree-*`).
- [ ] Turn on Discussions, upload the social preview image (`site/out/opengraph-image`
      after `bun run build`). The issue chooser already sends questions and ideas there
      (`.github/ISSUE_TEMPLATE/config.yml`).
- [ ] Pull request checks on GitHub Actions (free once public). The workflow is written
      (`.github/workflows/ci.yml`: fmt, clippy -D warnings and tests on Ubuntu, macOS and
      Windows runners, the core library on stable, the license files, cargo deny, the
      site's lint and build) and has never run: watch its first run, above all the
      tests on macOS and Windows, which have never run on GitHub's machines. Runs from
      forks wait for the maintainer's approval (the repo setting for first-time
      contributors).
- [ ] Upgrade the site's Next.js: the pinned 16.4.2 has a published security advisory
      (Dependabot's security update will offer the fix). The upgrade prompt that stops
      `next build` appears only when a coding agent runs the build, not on CI runners,
      so the `site` check is not blocked by it.
- [ ] Protect `main`: pull requests only, checks must pass, no force pushes.
- [ ] Labels: the list is `.github/labels.yml` (with undo, usage and drill too), and
      CONTRIBUTING.md ("Labels") has the `gh label create` loop that makes them. Then open
      10 to 15 good first issues from small TODO items, each with where in the code to look.
- [ ] Turn on private vulnerability reporting (SECURITY.md and the issue chooser point to
      it), Dependabot alerts and security updates. `.github/dependabot.yml` (weekly,
      grouped: cargo, the site's bun packages, GitHub Actions) starts by itself once public.
- [ ] A private contact for the code of conduct: CODE_OF_CONDUCT.md says reports can go
      privately to the maintainer, and no address is listed.
- [ ] cargo deny checks only the Linux targets (`deny.toml`); add the macOS and Windows
      ones and fix what they find.

## Next up

Open as of 2026-11-18, most urgent first. Each moves to "Done" with its
commit once it lands and is tried on a real screen.

- [ ] **Programs that say how to resume, and why they wait** (M, 2026-12-06,
      `osc7577`). Shell tabs read OSC 7577 reports (`src/resume.rs`, the
      view's `terminal/resume.rs`, `ui/program_resume.rs`): signed with the
      tab's `OSC7577_TOKEN`, kept in `tabs.json` as `resume`, run once with
      sh when the tab starts again, only for the programs in
      `resume::TRUSTED` with the arguments each resumes with, and a path
      only where the real program lives. OSC 7501's `kind` and `msg` show in
      a waiting tab's status tooltip (`src/program_status.rs`), with its id
      grammar and limits checked and at most 256 records a tab. Unit tests
      play the spec's example reports and its table of invalid ones, and a
      real terminal carries a signed report to the reader. Left: try both
      with a real Neovim and Claude in a window; the pid's start time (a pid
      reused while kennel runs); Windows, which keeps and starts nothing
      since there is no sh to hand the command to
      (`platform::can_resume`); `ctrl+z` in a resumed program, which sh does
      not suspend; and a way to see and edit the stored command.

- [ ] **Literals left in views** (S, 2026-12-01, `polish-hold-the-line`).
      `scripts/check.sh` allows a few sizes not in `style.rs` yet: the
      more menu's fallback place and the account menu's drop in `pane.rs`,
      the pane status pill's 18 px height, and the 1 px radii in
      `panes.rs` and `tab_row.rs`. Each moves to a `style.rs` name and its
      entry goes. The check doesn't see a literal inside arithmetic
      (`px(10. + S6)`) or a size constant a view defines for itself.

- [ ] **"New tabs run" pop-up shows no logo when closed** (S, 2026-12-02,
      `r2-settings-page`). With an agent of your own it is a pop-up button
      whose closed face names the program in use with no mark, while its
      list and the segments it replaces show one. `controls::popup_button`
      needs a leading mark slot (round 2's controls.rs follow-up). Crossing
      SEGMENTS_MAX either way also leaves `SlideKey::Program`'s thumb where
      it was, so going back to segments can glide from a stale segment;
      fx needs a way to forget one key's thumb.

- [ ] **Agent logos** (S, 2026-11-30, `agent-icons`). Each tab shows its
      agent's logo (`ui/logos.rs`, `assets/logos/`, credits in
      `assets/logos/THIRD_PARTY.md`), before its name in the sidebar, the
      pane header and the switcher. Left: rovodev draws Atlassian's mark
      until Rovo Dev's own icon (`@atlaskit/logo`, `rovo-dev/icon.js`) is
      fetched; auggie, maki and fx have no logo file to carry; hermes's
      portrait is muddy at 16 px; copilot's goggles are an icon GitHub
      calls deprecated. crush's heart is FSL-1.1-MIT, which is not an OSI
      license (it turns MIT two years after each release), so the binary's
      license list gains it: kennel-git's PKGBUILD lists it now, and
      kennel-bin's, Homebrew's, Scoop's, the metainfo and the Nix package
      need it at the release that first ships it (release.sh checks the
      PKGBUILDs). nixpkgs counts FSL as unfree, so the Nix package would
      need allowUnfree: decide then whether crush keeps its logo. Tried on
      a Mac in dark and light, not yet on Linux or Windows.

- [ ] **Codex: archived sessions, the shared server, encrypted messages**
      (S, bugs, 2026-11-29, `codex-fixes`). Landed on the branch, tested on
      fixtures and a throwaway `CODEX_HOME` only; needs a real Codex 0.157+
      before it moves to Done:
      - `archived_sessions/` is read everywhere `sessions/` is; the picker
        and library mark "Archived", and opening one says to run
        `codex unarchive` (Codex refuses to resume it).
      - Under Codex's shared server (`app-server-daemon/daemon.pid`) no tab
        holds its rollout, so a new Codex tab goes by folder and time.
        Left open: `/new` and `/resume` aren't followed there; the server
        runs tool commands with the first client's environment, so a
        folder's variables other than `CODEX_HOME` miss later tabs (offer
        `--no-daemon` for Codex tabs? ask the owner first).
      - Encrypted agent messages (openai/codex#28058) are never words; an
        edit after one names no prompt.
      - Not handled yet: Codex's `local_thread_store_compression` feature
        (off by default, under development) turns rollouts older than 7
        days into `.jsonl.zst`, which no reader opens.

- [ ] **A look before waking a tab** (M, 2026-11-30, `wake-look`). Landed
      on the branch, tested with process lists as data only; needs a real
      screen and a real Codex before it moves to Done. Waking a tab, a batch
      (`wake_all`, `Act::Wake`), “Continue Them” and the tab Kennel starts on
      at launch go through `ui/wake_look.rs`, which reads the processes off
      the UI thread and judges them with `platform::wake_holder`; the tab
      shows “Starting” while it looks:
      - Of Kennel's own processes only the tab's own last program
        (`Tab::stopped`'s pid, still dying after a sleep) and the
        `codex app-server` usage probe never count. Another tab whose status
        line reports the session shows, a Claude tab settled on another
        session doesn't count, and anything else in a tab (a Claude typed
        into a shell tab, a Codex tab that `/resume`d the session) counts by
        the rules below as that tab's (`OwnTabs::firsts`), or as a
        stranger's when it is under Kennel but in no tab Kennel knows (a
        dead parent's id kept on Windows).
      - A Claude counts by its command line naming the session, by
        `--continue` in the folder, or, in the folder or a worktree of its
        repository, once the transcript was written after the tab last ran
        (`Tab::stopped`, or Kennel's start). A Codex counts by its command
        line, by holding the rollout open (`open_files`, Linux and macOS),
        or, where that can't be read, by `resume --last` in the folder; and
        any Codex once the rollout was written, since a failed read of its
        open files comes back empty. Codex's shared server holding it counts
        only once it was written.
      - Not counted, on purpose: a Claude in the folder that `/resume`d the
        session and has written nothing since the tab last ran (or since
        Kennel started). Counting every Claude in the folder asked far too
        often. Reading each process's start time and counting one that
        started after the transcript's last write would catch it.
      - A batch starts the free tabs after the first read and asks once
        (`Confirm::WakeElsewhere`, naming the tab and its holder for one,
        each program once for several); tabs left while you went on, or
        while the window closed, get a toast with “Wake Them”. Launch never
        leaves its tab asleep for a key or an overlay.
      - A holder found within 3 s of the tab stopping is looked at again
        every 100 ms until then, on the background executor's timer (npm's
        Codex leaves the real binary behind for a moment, reparented).
      Still to try: on the real screen, wake a tab whose session a terminal
      resumed, wake a batch with one held, sleep and wake a Codex tab
      quickly (npm's Codex), and start Kennel on a tab whose Claude outlived
      a crash, then “Continue Them”; with Codex 0.157+ under its shared
      server, whether the server keeps a slept tab's rollout open (then
      only a write since asks), and whether a terminal Codex client that
      `/resume`d the session is caught by the rollout's write time alone. On
      Windows (no open files), Codex tabs ask only on a command line,
      `resume --last` or a write since.
- [ ] **Claude's usage goes stale** (S, bug, 2026-11-22): on the owner's Mac
      the popover said "As of 5 h ago" for Claude while Claude was in use,
      and Refresh changed nothing. Landed on `prelaunch-usage-live`, needs a
      try on the real screen before it moves to Done:
      - The popover's one "As of" line went by the oldest figures of every
        account, so a Codex rollout's last turn or a second Claude account's
        cache made it say "5 h ago" over new Claude figures. Each account
        now says its own age, its source and what updates it.
      - A status line run again with no answer since (Claude's
        `refreshInterval`, a key, a mode change) counted as a new reading.
        Now a report of the same session with the same
        `cost.total_api_duration_ms` and figures keeps its first age.
      - Figures over 30 minutes old are grey in the popover and the meter.
      - Refresh only shows with a Codex account and says it asks Codex;
        nothing Kennel may do brings Claude's sooner.
      - Checked against Claude 2.1.326's status line input: `rate_limits`
        has `five_hour` and `seven_day` with `used_percentage` and
        `resets_at` (unix seconds), only for subscribers after the first
        answer and only while their reset is ahead, as Kennel reads them.
        `.claude.json`'s `cachedUsageUtilization` on the owner's Mac was
        42 h old on 2026-11-26: Claude Code rewrites it rarely, so it is no
        stand-in for live figures.
      Still to find out on the owner's Mac: whether his Claude tabs report
      at all (a Claude typed into a shell tab, or run outside Kennel, never
      does; nor one in a folder he hasn't trusted, or with
      `disableAllHooks`). If a Kennel Claude tab that is working still shows
      old figures, look at whether its `--settings` reaches Claude and the
      bridge's exe path still exists (a dev build's target folder removed
      under a running Kennel would leave every tab's bridge missing).

- [ ] **Native feel, the hard parts** (M), after the makeover rounds:
      - Scrolling that feels like the system's: momentum and elastic
        bounce from the trackpad in every list, sheet and the terminal's
        scrollback, smooth line-by-line wheel scrolling, scroll position
        kept per list, no jump when content above loads. Check against a
        native app on a Mac with a trackpad and a mouse wheel.
      - IME: composing text (Chinese, Japanese, Korean, accents by long
        press) in every field and in the terminal, with the uncommitted
        text drawn at the cursor and the candidate window placed under it;
        tried with the system's Pinyin, Kotoeri and 2-Set Korean inputs.
      - Accessibility end to end: VoiceOver, Narrator and Orca read every
        surface in order (the names landed; the tree and focus order need
        a real screen reader pass).
      - Static content drawn once and kept (the sidebar's quiet rows, the
        key list, theme cards), so redraws stay cheap as tab counts grow;
        measure frame time with 100 tabs.
      - Effects GPUI's renderer is weak at (gradients, blend modes, blur)
        stay out of the design; vibrancy only if it can use the system's
        own material through the platform module.
- [ ] **Native feel: scrolling** (M), the first line of "Native feel, the hard
      parts" (sc-nf-scroll, ui/scroll.rs):
      - [x] The momentum is the system's: macOS and Windows send it as more
        deltas after the fingers lift (gpui on Linux sends no lift and no
        momentum). A trackpad pulling past an end stretches the list on a
        rubber band (BAND, never more than its height) and springs back in
        BOUNCE once the fingers lift; a flick or momentum into an end
        bounces at the speed it hit, at most BOUNCE_SPEED. A wheel notch
        glides (GLIDE) in lists and sheets, and the scrollback steps a line
        or a few a frame. Nothing asks for frames unless it moves, and
        reduced motion cuts both. Wrapped: the sidebar, settings, all keys,
        the switcher and picker palettes, the library, the timeline, who
        wrote, commit by session, race, the inbox, the mini window, the
        workspaces and accounts sheets, and the scrollback outside full
        screen programs. Menus and pop-up lists stay put, as native ones do.
        In the terminal only the cells move: its background, scrollbar and
        "lines up" badge stay put, and lifting the fingers lets the band go
        wherever the pointer is.
      - [x] Each workspace keeps its place in the sidebar's list (in memory).
      - [ ] No jump when content above loads: gpui's lists don't anchor to a
        row, so a list that grows above the view still moves it.
      - [ ] Try it on a Mac with a trackpad and a mouse wheel against a
        native app (the band's feel, the bounce off momentum, the wheel's
        glide), and on a Windows precision touchpad, whose Started and
        Ended phases should give the stretch too.

- [ ] **The makeover on a real screen, first look (2026-11-22)** (M, bugs):
      from a screenshot of the 511120ab build on a Mac, Settings ›
      Appearance in kennel black:
      - [x] The theme grids overlap the headings below them: the "Light theme"
        heading and its line draw over the dark grid's second row, and the
        "Terminal" heading over the light grid's last row. The page's blocks
        shrank to fit the sheet; they keep their height now (sc-scale).
      - [x] Settings opens as a sheet inside the pane with the terminal showing
        around and below it (its text runs at the right edge and under the
        sheet's bottom), with no scrim, so it reads as broken rather than
        as a page or a dialog. It is a page of the window now: the nav on
        the sidebar's plane (240 px, 36 px rows), the settings in one
        column up to 800 px wide on the island (sc-settings).
      - [x] "Browse themes", "Done" and "Show in Finder" float at the bottom of
        the settings nav, apart from the themes they belong to. "Done" is
        at the page's top right, "Browse themes" and "Keep" beside the
        gallery, the key list's offers beside "Reset all", and the folder
        button in About › Settings folder (sc-settings).
      - [x] The sheet's scrollbar sits halfway down its right edge, not along
        the scrolled area. It runs down the island's right edge under the
        header (sc-settings).
      - [x] The interface size row still spells its keys out as keycaps
        ("^ ⌘ = bigger, ^ ⌘ - smaller, ^ ⌘ 0 resets"), as does font size.
        Every settings row names keys as grey words now (sc-settings).
      - [x] The theme card tooltip covers the cards beside it. Gone: the
        gallery's heading names the card under the pointer, its author and
        license, on one line cut short so hovering never moves the cards
        (sc-settings).
      - [x] Every sidebar row ends in Claude's "✳" title glyph, asleep ones
        too: noise repeated down the whole list. The mark shows only while
        the tabs run more than one program now (sc-scale). The session picker
        does the same for its rows, and the quick switcher drops the dot of
        a tab that is only running (ui-scale taste pass).
      - [x] Every tab row shows its agent's logo again, even when all the
        tabs run one program, as do the quick switcher, the picker and the
        library (always-logos).
      - [x] Everything is too small for a real screen: 12 px text, 12 to 14
        px faint icons, one grey for names, glyphs and counts. sc-scale sets
        names at 14 px, meta at 12 to 13, dialog titles at 16, icons at 16
        (18 on the bars, 32 px hit areas), rows at 36 and 52 px, the sidebar
        at 300 px, a 1.75 stroke, and two text tones. Still to look at on
        the screen: every sheet and dialog at 1280x800, and a desktop.json
        that saved the old 264 px sidebar keeps it.
      - [x] Grey names, grey glyphs and grey count pills, so nothing leads,
        and a dot on every running row. Rows show a status only when it
        says something (working, waiting, exited, unseen), folder names are
        bright with a quiet figure for a count, the sidebar's count leads
        with "2 waiting" or "3 working", and the pane header is a trail
        "folder / tab" with no running dot and memory only in the path's
        tooltip (sidebar-five)
        (sc-sidebar). Still to look at on the screen: whether an empty
        status slot reads as aligned or as a hole, and an age on the
        second line, which would need the row to redraw as time passes.
      - [x] The selected accent swatch's ring crowds its neighbour. Swatches
        are 22 px, 20 apart, so the ring keeps 16 px clear (sc-settings).
      - Still to look at on the screen (sc-settings): the settings page at
        1280x800 and 1512x949, the traffic lights over its nav, the page
        with Kennel's own window buttons on Linux, four theme cards a row
        at 800 px, 16 px section titles and 60 px rows on every theme.
      - [x] The quick switcher floats over the terminal with no backdrop,
        names each folder twice (a heading row and a chip on every tab),
        highlights with a flat grey bar, ends rows in mono paths of every
        length ("~" alone on one) and a loose "Current". Palettes have a
        firmer edge and deeper shadow now, the keys' row is lit in the
        accent, a folder is named once, paths are quiet and only shown
        when they tell rows apart, and "Current" is a tag (sc-palette).
        The workspaces and account palettes light their row the same way
        now (they lifted it in grey, as a sheet's list does), at 40 px with
        16 px marks, and their row's buttons and dot turn accent_fg on it
        (ui-scale taste pass). Still to look at on the screen: the lit row
        in every theme, and the workspaces row's buttons on it.
      - [x] The usage popover is cramped, says "Resets in … / As of … ago"
        under every block, has thin bars, and covers the sidebar under the
        header even when the meter at its foot opened it. Each account now
        leads with its name (14 px medium), its limits as 14 px names with
        the figure beside them over 6 px bars (was 4), the reset time once
        under each; "Usage as of …" once at the foot, by the oldest figures;
        360 px wide (was 320), 16 px insets (was 12), 32 px lines; opened
        from the meter it rises from above it. The meter is 48 px (was 36),
        13 px names, bright figures (sc-r2-usage). Still to look at on the
        screen: the popover from the meter and from the header, with two
        accounts and with a forecast line.
      - [x] The usage popover still read as a tall plain list: a heading,
        a thin grey bar and "Resets in 2 days" on its own line for every
        limit, nine tabs and a paragraph about estimates. Now each account
        leads with its agent's mark, its name and the plan as a quiet tag
        on the right; each limit is one 24 px line (name, a 6 px bar in the
        accent, warn from 80% and danger from 95% with its figure, the
        time to the reset as "2d 0h"); the tabs list shows the top 5 with
        "4 more tabs" for the rest and the estimates note as the heading's
        tooltip; memory is one line with "Sleep idle"; "As of …" sits once
        at the foot beside "Last 7 days…"; 332 px wide (usage-redesign).
        Tested in the unit tests (the color thresholds, the top-5 cut, the
        short names and times). Still to look at on a real screen: both
        light and dark themes, two accounts, a forecast line, a long tab
        name, and whether the accent bars sit well next to amber and red.
      - [x] Every overlay as a layer (sc-r2-base): the scrim under dialogs,
        sheets and palettes is deeper (black at 56% in the dark, was 40;
        the theme's ink at 26% in the light, was 16), popovers, menus and
        toasts take the dialogs' firmer ring and a deeper drop, a control
        that can't be used is the control at DISABLED (50%) strength (a main
        or danger button turns plain first, so undo's "Restore
        everything…" is no longer a muddy orange; menu lines and settings
        sections fade the same way, and a menu line's note saying why it is
        off stays muted at full strength, 4.5:1 or more on the popover),
        the light themes' chosen row is 17% of the ink (was 12; tested at
        1.2:1 or more on the chrome, 1.23 to 1.40 across the light
        themes), every chevron is 14 px, and one-line names and paths in rows end in an ellipsis
        rather than being clipped mid-word (the timeline's list among
        them). Still to look at on the screen: the deeper scrim on every
        theme, the light theme's chosen row, and whether popovers over a
        busy terminal now read as a layer.
      - [x] All keys splits each key into boxed caps ("⌘ T then ⇧ ⌘ B"), long
        lines wrap their caps onto a second line out of line with the rest,
        and the filter wears a heavy orange ring. Each shortcut is one quiet
        chip now ("⌘T → ⇧⌘B"), arrows under the same modifiers share one
        ("⌥⌘ ← → ↑ ↓"), a line's keys stay on one line (a test checks every
        default line fits at the narrowest two-column window, 1000 px, else
        the columns stack) and its bright words wrap beside them, groups are
        24 px apart, the workspaces' seven keys are two lines, and the
        filter is 240 px with no ring (sc-r2-keys). Still to look at on the
        screen: the chips in tooltips and Settings › Keys, and a Mac's
        glyph chips at 12 px.
      - [x] The library (from the owner's screenshots): its header crammed two
        segmented groups beside the search, project headings showed mono
        paths, every row started with Claude's mark, the preview's actions
        were bare words in a wrapped row, "Search inside" floated at the
        bottom right, and ⇧⌘O clashes with task apps' global key.
        The search has "Search inside" beside it and a toolbar under it (the
        view and the usage days left, the agent right), a heading keeps its
        path only when two projects share a name, the agent mark shows only
        while the list holds more than one agent's sessions, rows are 40 px
        with 13 px figures, the preview has "Open", "Fork" and "Continue in…"
        as buttons and a "Copy" group (answer, id, path), and the Mac key is
        ⇧⌘L with ⇧⌘O kept (sc-r2-library). Still to look at
        on the screen: the toolbar wrapping in a narrow window, and the copy
        group at the detail pane's 300 px.
      - [x] Undo's timeline at the new scale (sc-r2-timeline): "Copy as
        Markdown" floated by the copy's title as bare grey words; it is a
        small raised button now. The copy's title is 14 px medium (was 13),
        a copy's time and counts in the list 13 px in figures of one width
        (were 12), the picked copy's name medium and its time a tone
        brighter on the lifted fill, and a row is held to the list's width
        so its name ends in "…". "Nothing changed since" sits with room
        round it, a little above the middle of the column. Still to look
        at on the screen: the list at 300 px with long tab names, and the
        picked row in every theme.
      - [x] The new tab dialog has no hierarchy (its "New tab" title no larger
        than its labels, labels small grey, uneven rhythm), a loose "⌥⌘T Jump
        here" on the task row, "More agents" with its count far right, tiny
        switches; the quit question is a tiny dialog of small text; the empty
        inbox is a small sheet with a tiny icon and the key in its sentence
        (sc-r2-dialogs). Dialog titles are 17 px semibold (Type::Dialog, was
        16 px Title), what they say 14/21 (Type::Reading, was 13/20 Prose),
        field labels 13 px medium muted (were 13 px regular secondary), padding
        24 at the sides and 20 above and below (was 16 and 16/12), 20 between
        fields (was 16) and 24 above the buttons (was 16), buttons at least 88
        px wide, dialogs 520 px (was 480) and questions 440 (was 416). The run
        choice is 40 px (was 32) with 14 px names, "More agents" 32 px (was
        28) with its count after its words, the task's key in its label's
        tooltip, the switches one group, switches 36x20 with a 16 px knob (was
        32x18, 14) on 36 px rows (was 32). Empty states put their 32 px icon
        in a 64 px well, a 16 px title (was 13) and a 14 px line (was 13), in a
        280 px space in palettes (was 144); the empty inbox's line has no key.
        Still to look at on the screen: the new tab dialog at 1280x800 (it is
        about 520 px tall now; ROOM is 540), the well's fill on every theme,
        and the agent, environment, set, watch and prompt dialogs at the new
        rhythm.
      - [x] A tab's right-click menu is 24 lines, nearly the window's height,
        shows no keys, and is 220 px of small type and tiny icons. Its top
        level is about a dozen lines in four groups now (the tab; its agent:
        undo, last answer, saved prompts, "Session", "Account"; the brake
        and "Notifications"; "View", "Move", "Working folder"; then close),
        the rest in those submenus; every line with a key shows it in quiet
        text on the right, submenus too; lines are 14 px with 16 px icons,
        26 px tall on a Mac (was 24), in menus at least 256 px wide (was
        224) and submenus 224 (was 176). The folder's and a selection's
        menus move things from "Move" too, and a submenu too tall for the
        room below rises above its menu to the window's top and scrolls
        past that (sc-r2-menus). Still to look at
        on the screen: the menu at 1512x949 in kennel black and a light
        theme, and a long "Move" submenu with many folders and workspaces.
      Also still open: tab rows can't be dragged.

- [ ] **UI consistency pass on a real screen** (S): built on
      `ux-consistency` (2026-11-19), unit and headless tested only. Look
      at: a long tab name in undo's sheet and a long race task (cut with
      "…", tooltip, folder still shown); who wrote this in a narrow window
      (the file name and `:line` stay); every sheet opening at one top, and
      the library and who wrote this at 720 px (they were 780 and 760: do
      enough rows still show?); the race, undo and commit footers, with the
      main button first on Windows; library and race rows lighting under
      the pointer; the race's lane agent buttons and "Side by side" with
      `tab`; the library's gray "Live". Undo's timeline and a race still
      have a fixed 420 px body rather than filling the sheet's height, and
      the key sheet isn't fixed-height; make those fill the frame once
      seen on a screen.

- [ ] **Tab rows can't be dragged** (S, bug): on a Mac in the release build
      of 75bef98, pressing a tab row and moving the mouse only opens the
      row; nothing lifts, so no reordering, no drop on a folder, a
      workspace or a pane. A 2026-11-06 build dragged fine. Being fixed on
      `fix-tab-drag`; check folder rows and pane header drags too. A drop on
      the pane did nothing even where rows lift: the press on a row opens
      its tab in the focused pane, so the tab was dropped on itself.
      `sidebar-drop-split` brings back the tab the press replaced once the
      drag reaches the panes (`reopen_under_drag`, headless tested in
      `ui/panes.rs`). Left: try it on a Mac, and if rows still don't lift
      there at all, that part is between AppKit and GPUI, not found yet.
- [ ] **The key sheet on a real screen** (S): its right column ran off the
      sheet with its keys cut off; 75bef98 lets both columns shrink. Look at
      it again in a window as wide as the sheet's limit and in a narrow one.
- [ ] **Accounts by name on a real screen** (S): built on
      `feature-accounts-ux` from docs/design/accounts-ux.md, unit tested on a
      Mac only. Look, dark and light, at Settings › Accounts (rows, "New
      tabs", the buttons, "Found on this computer", the add and rename form),
      the welcome's "Kennel found 2 more Claude accounts" card, a stopped
      tab's card with "Resume on X" beside "Move back", the account
      submenu from the pane badge, the row's account, the tab menu and
      `switch-account`, the new tab dialog's account "Change", "Run new tabs
      on work?", the low-account toasts, and the switcher's "Add account…"
      row. Check with a real Claude that a brief held for an unsigned account
      is typed once the agent is ready after `/login`, and with a real Codex
      that it starts on the empty `CODEX_HOME` Kennel makes. KENNEL_DEMO:
      `accounts`, `account-add=NAME`, `account-add-form=NAME`,
      `account-rename=NAME`, `account-submit`, `account-default=NAME`,
      `account-pick=NAME`, `account-menu`, `accounts-found`. Owner's call still open: whether making that one
      empty Codex folder is fine, and the keys `alt+shift+l`,
      `ctrl+shift+f4`, `alt+cmd+l`. Not built from the design: an account
      list in place of "Change" stepping in the new tab dialog, the found
      card's name fields (names are edited in Settings), "Use for a
      workspace…" for any workspace (the row's button does the one on
      screen), a pane line for signing in (a toast says it), the offer in the
      inbox entry, the folder environment dialog's "Account name" editing an
      added account's entry, and race lanes on added accounts.
- [ ] **Workspace accounts on a real screen** (S): built in 2152f37 and unit
      tested only. Look, in a dark and a light theme, at the switcher's
      row ("3 tabs · work" with the person mark) and its account button,
      `a` in the switcher, the strip's person mark and its tooltip, "Account
      for Work" and "Account…" in a folder's menu, the questions ("Change
      Work's account?", "Change api's account?", "Delete api?", "Move api
      out of its account?", a move to a workspace on another account), the
      failed tab's card and its "Move back" to a workspace, the picker's and library's `acct:` chip with its
      tooltip, and "Continue in…" offering a workspace. KENNEL_DEMO has
      `space-account`, `space-account-pick=NAME`, `space-account-env` and
      `folder-account=N` for screenshots; these need weston, so not on a
      Mac. Also run `desktop/packaging/windows/build.sh clippy` and
      `scripts/check-macos.sh clippy` on Linux for this branch. Left for
      after it: a
      `--workspace NAME` flag for `open`, only if people ask for it.
- [ ] **The four fixes that failed review** (M): three are rebuilt on main
      and landed 2026-11-18: `critique-fix-0` (8 UI bugs, among them a new
      tab silently joining the focused tab's folder and account),
      `critique-fix-11` (edits.rs, A20: a long file's diff that runs out of
      time keeps who wrote the lines that still match, at most `likely`, and
      lines it couldn't place say "Kennel couldn't tell"; commit by session
      refuses a change with such lines) and `critique-fix-12` (commits.rs: commit by session runs the
      prepare-commit-msg and commit-msg hooks through `git hook run`, says
      which hooks run, and signs off only when asked; still to try on a
      Windows PC, on Linux with Git 2.34, and its box on a real screen).
      `critique-fix-2` (an agent inside a tab could quit Kennel or open
      tabs through `KENNEL_SOCKET`) is replaced by `fix-doorbell-security`,
      landed too (see "Done"). Still to try on a real screen: the new tab
      dialog's folder line and "Change", a toast holding while `tab` is on
      its Undo, a submenu near the window's right and bottom edges, a CJK
      tab name in the pane header, and on a Mac the away brake while you
      type in another app and with the screen locked. The away brake still
      counts only Kennel's own keys on Linux and Windows (`power::idle`
      returns None there: GNOME's idle monitor and `GetLastInputInfo` are
      the way, each to be built and tried on one).
- [ ] **The UX audit of 2026-11-19** (L): 70 findings, each checked
      against the code, across native feel, motion, states, consistency,
      copy and speed (15 high: the Mac Edit menu has no Undo, Redo or Cut
      and greys Copy and Paste in fields; menu commands do nothing while a
      sheet is open; spinners turn under reduced motion; search inside
      flickers; the welcome never sees an agent installed later; a silent
      program stays "Starting"; long sheet titles and paths are cut badly;
      dialog footers are built six ways; hard-coded keys in copy; "Delete
      folder" reads as deleting files; raw save errors; tabs.json written on
      every tab switch on the UI thread; Claude wakes walk its projects on
      the UI thread). All six `ux-*` branches landed together on
      `integrate-ux` (2026-11-20), merged over main's newer features, with
      their rules carried to those: `switch-account` and `saved-prompts`
      close a sheet in front and grey under a form like the other commands
      (`make_way`, `commands_live`); the saved prompt and account fields
      take the type scale (`bare_input` with a `Type`); the saved prompt
      and watch dialogs' switches are `switch_row`s; the accounts list's
      rows light under the pointer; an account's folders cut from the
      start with a tooltip; the keys sheet's empty title uses `quoted`;
      saved prompts' names drop what wouldn't draw (`shown_title`); the
      mini window's close tooltip looks its key up; the one-account toast
      opens Settings › Accounts; and tabs.json's writer reports each
      write's result so a save that fails says so once and again when it
      works (`writes::soon`, `Saving::Tabs`). Speed and states are under
      "Done"; native's checks are under the Mac menu bar items below and
      consistency's in "UI consistency pass on a real screen".
      Motion's 12 (still spinners and halo under
      calm, search inside swapping results in one frame, quick look's fade
      out, closed hand while dragging, pixel springs resting at half a
      pixel, the switch track following its knob, steady segment weight,
      checkbox hover, "Clearing…", the worktree busy toast, the held yes
      dimmed), with unit and headless tests; still to see on a real screen:
      the switch's accent fade, the drag cursor on each system, and the
      busy toast's spinner. The clear button's fixed width was left out.
      Copy's 13, tested without a screen.
      Left there: screenshots of the workspaces footer at 480 px, the
      longer add agent note and the submodule notes in the new tab dialog;
      filter word hints under the session search (a new surface, the
      owner's call); an "Open settings" button in the timeline's and the
      usage popover's empty states. Left for this item: every surface on
      a real screen on each system, then move it to "Done".
- [ ] **Linux and Windows build and run everything from 2026-11-15 and 16**
      (S): `scripts/check.sh --all` on Linux and a build on a Windows PC.
      Type-checked from a Mac on 2026-11-19 with `scripts/check-cross.sh`
      (stand-in pkg-config, stdio.h and llvm-rc): `cargo check` and
      `cargo clippy -D warnings` over the workspace and all targets pass for
      x86_64-unknown-linux-gnu and x86_64-pc-windows-msvc on Rust 1.95.0
      and 1.99.1; the one error was stable clippy's `chunks_exact` lint in
      `tray/sni.rs`. Still unverified: linking against the real system
      libraries, the Windows resource file (`build.rs`, gpui's manifest),
      running the tests on Linux and Windows, and the app itself on each.
- [ ] **The tray menu on a real screen** (S, `polish-tray`): "Settings…"
      opening settings from the menu bar on a Mac and from the tray on
      Windows and Linux, the "2 more in Kennel" row, and the tooltip
      ("2 working", "1 waiting") everywhere it shows. Left from the plan:
      real section headers for "Waiting on you" and "Finished" on macOS 14
      and later (`NSMenuItem.sectionHeader`), behind `platform/macos`; they
      draw as greyed-out items until then (`tray/tray_icon.rs`).
- [ ] **Try the review fixes of 2026-11-18 on a real PC** (M): landed on
      `land-review-fixes` from a Mac, where the Windows and Linux code was
      only type-checked. Still to try: on a Windows PC, an agent installed
      while Kennel runs being found without a restart (`critique-fix-5`),
      `ctrl+c` and a right click copying a selection, a right click with none
      pasting and `ctrl+v` pasting (`critique-fix-6`), and installing again
      keeping the old Kennel, with an install stopped halfway bringing it
      back (`critique-fix-14`); the image paste key there (Claude's `alt+v`,
      Codex's still in testing, `critique-fix-7`); "Continue at the reset"
      reading the zone Claude names on Windows (`critique-fix-8`); the
      window reopening where it was, on its display and maximized or full
      screen, on Linux and Windows, and on X11 with several monitors at the
      top left (`critique-fix-4`); and OSC 52 copies from real vim, tmux and
      Codex on a screen, with the setting and the toast (`critique-fix-3`).
      The Linux `open_files` build is in the "Codex tabs that can't tell"
      item below. Also `scripts/check.sh --all` on Linux for these commits.
- [ ] **Not built yet**: nothing from this list. Race the agents is built
      (see Done) and needs a real screen; so does the mini window.

- [ ] **The tripwire, the rest** (M): built on a branch (src/risk.rs,
      desktop/src/tripwire.rs, ui/tripwire.rs): a copy as soon as a working
      tab's agent queues a command that can destroy files, and a toast after
      the turn past 50 files deleted or emptied. Tested on a Mac with a
      stand-in agent that logs `rm -rf` and runs it with `sh`, the classifier
      on a table of commands, and the state of a turn that asks before a
      command (copy taken while it waits, judged once idle). Left: measure
      whether Claude writes a tool_use to its transcript before it reports
      itself blocked and before it runs the command, and how long before, in
      auto mode and in prompt mode; check that a permission prompt reaches
      Kennel as `state=blocked` with no source, and a background agent's as
      `state=blocked:id=...` (the tripwire goes by the agent's own prompt
      only, tested with the signs alone); how often a command run
      without asking finds no copy done before its logged time; a real Claude and a
      real Codex tab on a screen, the toast and "Open undo" in screenshots
      (no KENNEL_DEMO step drives it yet); the red state on the tab row the
      design asked for (only the toast is built); Linux and Windows builds
      and runs (`scripts/check.sh --all`); undo's full disk and case-blind
      tests on Linux, since the copy goes through the keeper's queue; how
      often the half-second reads cost CPU with ten tabs at work.
- [ ] **The drill, the rest** (M): `kennel-desktop drill` built on a branch
      (desktop/src/drill.rs) and the "Drill report" issue template; it runs
      undo's store, a restore and its undo, the tripwire's classifier and
      the brake's share and trip on a throwaway project in the state
      folder's drill/, and prints a Markdown report. Run on a Mac. Left:
      Linux and Windows runs (Windows without `sh` takes the fallback that
      removes files itself; untried); a "Try it safely" row in Settings ›
      Undo that opens a tab running the stand-in agent and walks the
      timeline on screen, with "Copy report"; esc and sleep on a real tab
      for the brake half; the casefold probe on a disk that ignores case on
      Linux.
- [ ] **Rebuild from the transcripts, the rest** (M): `kennel-desktop
      recover FOLDER` built on a branch (edits::Index::rebuild,
      desktop/src/recover.rs), writing only into a new folder beside the
      project. Tested on hand-written transcripts and a property test of
      random edits with damaged records. Left: real Claude transcripts of
      Edit, MultiEdit and Write from several versions, whether Claude logs
      an `rm` as a `bashEditDiff` that takes every line out (the one command
      `rebuild` passes over), and whether its lines keep a CRLF file's \r
      and say "\ No newline at end of file" (a patch with no \r can't tell
      line endings changed by hand before the `rm`), above all whether
      MultiEdit's outcome logs `edits` and `originalFile` as read here (a
      MultiEdit without them is refused now); whether Write's logged content
      is byte for byte what landed on disk (line endings on Windows); the
      timeline's "12 files newer than this copy can be rebuilt" with a
      preview, going through restore with its own copy first, which waits
      for undo's full test bar and a review that tries to break it; Linux
      and Windows runs; a big history's speed.
- [ ] **Turn receipts, the rest** (M): built on a branch
      (snapshots/turns.rs, receipt.rs, ui/receipts.rs): a copy as each
      Claude or Codex turn ends, a receipt on the inbox row and the copy, and
      "Undo this turn…" in the timeline. Tested on a Mac: the turn's plan
      and restore in throwaway folders, a property test of two sessions
      interleaving turns in one folder, facts::turn on a fixture. Left: the
      turn's share of the 5-hour window in the receipt (the design asked for
      it; share::Book::spent_by is the place); the start-up digest and
      grouping the timeline's copies by turn; a key for "Undo this turn"
      (a click only now) and screenshots of the receipt, the button and the
      preview; a real Claude and Codex turn, a turn that asks for permission
      mid-way on a screen (a prompt is the middle of a turn now, tested only
      on the status steps); how often a turn's first copy is late on a big
      folder, which leaves it with no receipt or undo; Linux and Windows runs;
      undo's full disk and case-blind tests on Linux with the new copy at
      each turn's end; whether a copy at every turn's end costs too much on
      a big folder with many short turns.
- [ ] **Git refs in undo, the rest** (S): built on a branch
      (src/snapshots/refs.rs): each copy notes the branches and the stash,
      the timeline lists what moved back, was deleted or dropped, and "Bring
      back" adds a branch or a stash entry. Tested on a Mac with real git in
      throwaway repos. Left: the rows and the button in screenshots (no
      KENNEL_DEMO step makes a lost branch yet); a keyboard way to bring one
      back (it is a click only); Linux and Windows runs, a Windows git on the
      PATH portable-pty gives Kennel; a repo whose refs are a reftable (read
      as none for now); how long `git rev-list --count` takes on a big repo
      with 60 copies open in the timeline; telling a `git stash pop` from a
      drop (both read as "popped or dropped").
- [ ] **Split view on a real screen** (built headless only; nothing of it
      has been seen yet). The split, the focus ring and its glide, the
      quieter headers and the rows' fills and layout maps in Kennel's own
      theme, a light one and a high-contrast one (`KENNEL_DEMO` steps
      `layout=two`, `layout=three`, `layout=big-left`, `layout=grid`,
      `split=right`, `split=down`, `split-key`, `pane-focus=N`,
      `zoom-pane`, `pane-line=N:SHARE`). Claude's screen and scrollback
      after a divider drag, a split and a close. A press in another pane:
      a drag selects from the first press, a plain click on a link only
      gives it the keys, and the wheel scrolls the pane under the pointer
      without moving the keys. The pane keys inside Claude, Codex and a
      shell on each system (`ctrl+shift+arrows` takes word selection from
      PowerShell on Windows). The title bar with two rows of panes: window
      dragging, double click to maximize, the Mac's lights in the top left
      pane, Windows' snap layouts and Kennel's own buttons in the top right
      one. CPU at rest with four panes of idle Claude tabs, and while the
      ring glides, and the ring staying on its pane's edges during a
      divider drag, a window resize and the sidebar's slide. One click on
      a header button (sleep, wake, more) or a side card's Wake in a pane
      without the keys does its job and gives the pane the keys; one on
      its close closes it and leaves the keys and the ring where they were.
      The ring gliding after a swap and after the focused tab is dropped
      into another pane.
      `ctrl+shift+left` and `right` still selecting words in PowerShell on
      Windows with one pane. A tab finishing in a pane hidden by zoom
      gets its unseen mark and notification. A screen reader reading
      "Pane 2 of 3, api" and the dividers. Still to build: the "new
      output" pill in panes without the keys (only the focused pane has
      it), dividers reached and moved from the keyboard (they are a
      splitter role only), and focus moves between panes announced to a
      screen reader.
- [ ] **Dragging into the split on a real screen** (built and unit tested,
      never seen: `KENNEL_DEMO` steps `drag-tab=N`, `drag-tab=selected`,
      `drag-pane=N`, `over=X:Y`, `over=list`, `drag-drop`, `drag-cancel`,
      with `KENNEL_SLOW=10` to catch the cards halfway). The feel of the
      preview's cards gliding between zones and fading on a drop, on a
      Mac, a Windows PC and a GNOME session, at 60 Hz and on a high
      refresh screen, in Kennel's own theme, a light one and a
      high-contrast one. The lifted row giving way to the chip as the
      pointer leaves the list, and coming back over it. A drop over every
      part of a pane: the terminal, a sleeping tab's card, the "new
      output" pill, the composer, the find bar. Dragging a pane by its
      header's map in the top row without moving the window (the Mac's
      lights and Windows' snap layouts too), and by a lower pane's whole
      header. A pane dragged onto the list leaving the split. CPU while a
      tab is held still over the panes and once the cards fade. Claude's
      screen after a drop resizes it once. Still to build: a drop line in
      the list for a pane held over it, esc to cancel a pane's drag, and the
      preview while the floating sidebar covers the panes.
- [ ] **Workspaces on a real screen** (built and unit tested, never seen:
      `KENNEL_DEMO` steps `new-workspace=NAME`, `workspace=NAME` or
      `workspace=N`, `workspaces`, with `KENNEL_SLOW=10` to catch the
      slide halfway). The strip under the sidebar's header in Kennel's own
      theme, a light one and a high-contrast one: its thumb gliding, the
      amber and quiet dots, a name too long falling back to the one-button
      strip, five workspaces. The slide between two workspaces of four
      panes each on a Mac, a Windows PC and a GNOME session, at 60 Hz and
      on a high refresh screen, and the CPU while it slides and at rest
      after (scripts/bench.sh); Claude's screen after a switch, which must
      not have redrawn. The switcher's rows, their rename and delete
      buttons on hover, digits, `n`, `r`, `delete` and `shift` with an
      arrow. A tab dropped on a name in the strip. The workspace keys
      inside Claude, Codex and a shell on each system: `alt+shift+space`
      and `alt+shift+pgdn` / `pgup` on Linux (and that no desktop takes
      `alt+shift+space`), `ctrl+cmd+o` and `ctrl+cmd+]` / `[` on a Mac,
      `ctrl+shift+f11` and `ctrl+f12` / `ctrl+shift+f12` on Windows,
      inside PowerShell and console programs. The question for a Claude tab dragged out of a folder
      that sets `CLAUDE_CONFIG_DIR`, for one moved to another workspace,
      for several picked from two such folders, and for a folder inside
      one moved on its own, from its menu and to a new workspace
      (cancelling must leave no new workspace). The slide clipped to the
      sidebar and the pane area both ways, docked and floating, and a drop
      made mid-slide landing where the preview showed, which assumes the
      pane's slide offset is in the bounds measured just before painting
      (`unshifted` in `panes.rs`). A tab dropped on the strip's name of the
      workspace it is already in, which must ask nothing and say nothing.
      Focus rings on the sidebar's header, strip and footer field where
      they meet the panel's edge, which now clips what is drawn past it,
      and the same at the pane area's edge. A double-click on a
      name you aren't on, which switches and then opens the rename. The
      window title naming the workspace in the taskbar, the Dock and
      Alt+Tab. Split view and workspaces built and run on Linux and Windows
      (`scripts/check.sh --all`, which this Mac can't run), and the TUI
      there opening and saving a `tabs.json` with workspaces and a split. Still to build: holding a dragged tab over a
      name to slide that workspace in and drop there (only a drop on the
      name, which moves it without switching, is built), dragging the
      switcher's rows to reorder them (`shift` with an arrow does it), the
      old workspace sliding out while the new one slides in (only the new
      one is drawn, coming in from its side and fading up), and a screen
      reader naming the strip's dots.
- [ ] **Transcripts Kennel hasn't checked, the rest**: edits.rs and share.rs
      count the records they can't read and leave a session from a version
      past `formats::CLAUDE` / `CODEX` unread (why, Who wrote this?, lsp,
      the brake). Left: the same for the session library's facts.rs and for
      `log`; a "Transcripts read: Claude 1.0 to 2.1, Codex 0.30 to 0.60" line
      in settings; fixtures from real Claude and Codex releases between and
      past those (the range is only as wide as the fixtures), moving the
      range when they pass; timing the extra version look on a large
      real history; and a format so changed that the finders match nothing,
      which the tally can't see: it stays at 0 of 0, the session reads as one
      that edited nothing, and its lines show as "not from a session Kennel
      can see" (a version past the range with no edit record at all, in a
      transcript that names the file, could say unknown instead).
- [ ] **What used to be here, the rest**: `why --was` and "Removed or
      changed here" in Who wrote this? are built and tested on hand-written
      transcripts (`edits::gones`). Left: "Restore these lines", putting a
      removed hunk back through restore.rs with a BeforeRestore copy first,
      previewed in the timeline, offered only while the lines around it
      still match; a look at it on a real screen; following removals in a
      worktree's edits merged into the clone; and timing it on a long real
      history (it follows them in the same replay as who wrote each line,
      timed so far only on generated transcripts).
- [ ] **Files Kennel couldn't read, on Linux and Windows**: a broken or unreadable
      `tabs.json`, `closed.json`, `agents.json` or `desktop.json` is never saved over,
      settings are saved off the window's thread, and a byte order mark reads fine.
      Tested on a Mac only (the unit tests). Left: `scripts/check.sh` on Linux, the
      Windows build and its tests (an unreadable file there should be "access denied"
      and stay unread, and syncing the folder is skipped), and on a real screen the
      startup warning for an unreadable `desktop.json`, a size key held down with no
      stall, and the last setting changed before quitting still there after a restart.
- [ ] **Resume fixes, left to try for real** (the unit tests pass on a Mac):
      new Codex tabs with a real Codex, which checks that Codex has written
      its rollout 2 s after Kennel first sees it working (a tab looks only
      from then, `Discovery` in `desktop/src/app.rs`, and takes the one
      unclaimed rollout in its folder that began after it started,
      `launch::discover_codex`; if Codex writes it later, the one there can
      be a terminal's or another tab's, and waking the tab runs two Codex on
      one session), before 0.1.0 ships; on a
      real Windows PC, a task with `&` or `"` for an npm Claude or Codex, and
      the editor variables tabs leave out; `why --open` against a running
      Kennel on a real screen (the ask first dialog, the many-sessions list);
      `scripts/check.sh` with Rust 1.95 on Linux.
- [ ] **Resume fixes, not built for Windows yet**: the editor's variables
      tabs leave out (`launch::outer`, `src/platform/windows.rs`) and the task
      left out for an npm Claude or Codex (`platform::cmd_mangles`,
      `ui/task.rs`) have unit tests on a Mac only. Run
      `desktop/packaging/windows/build.sh clippy` on Linux, then give each its
      line in CHANGELOG.md under 0.1.0.
- [ ] **Codex tabs that can't tell their session from another, on Windows**:
      on Linux and macOS a Codex tab now learns the rollout its own Codex
      holds open (`platform::process::open_files`, `launch::codex_held`) and
      follows `/new` and `/resume`. Windows still goes by time alone: a tab
      learns none while a second unclaimed rollout in its folder began after
      it started, so it starts a new session on its next wake and says so.
      Filling `open_files` there needs the process's handle table
      (NtQuerySystemInformation) or the Restart Manager, tried on a PC.
      The Linux side (`platform/linux/process.rs`, `linux/memory.rs`) has
      never been built: run `scripts/check.sh` and its test
      `a_file_a_child_holds_open_is_the_tabs` on Linux, and
      `desktop/packaging/windows/build.sh clippy` for the Windows stub,
      before this ships.
- [ ] **Tasks for an npm Claude or Codex on Windows refuse too much**: any
      `(` or `)` leaves the task out, so plain ones like "rename foo() to
      bar" have to be typed in the tab. Quoting for cmd's own rules would let
      them through.
- [x] **Onboarding and interaction polish** (landed 2026-10-18): a first-run welcome
      that reopens your newest session, a "getting started" list that ticks
      itself off, one-time tips, keys that light up when you use the mouse,
      press states and small confirmations everywhere. Extended 2026-11-16: the
      welcome counts the sessions Kennel found, the list goes on to a second part
      (undo, who wrote a line, the brake), three more tips (first copy, a fifth of
      the 5-hour window, three agents running), and empty lists name their key.
      The second part and the first copy tip were taken out in polish batch 5,
      with undo off on a new install: the list ends at All set after the daily
      keys, and waits for your first tab.
- [ ] **First run on a real screen**: screenshots of the welcome, getting
      started and each tip in a dark and a light theme, a try on
      each system, and the found line and the brake and sleep tips in a narrow
      sidebar.
- [x] **Tray icon on every OS** (Linux landed 2026-10-18; the Windows notification
      area and the macOS menu bar landed the same day, c47e88b; the menu bar is still
      to be tried in depth on a Mac): show Kennel, the tabs waiting on you, new tab,
      sleep idle tabs, and quit Kennel (with a confirm while agents work); a
      dot on the icon when something waits. Without a tray, a visible "quit
      Kennel" and Ctrl+Q (⌘Q on macOS). Quit from anywhere
      landed 2026-10-18: `kennel-desktop quit`, a "quit Kennel" action on the
      still-running notification, and a footer quit button without a tray.
- [x] **macOS and Windows**: platform modules (no OS checks outside them),
      Cmd shortcuts on macOS, ConPTY on Windows, process memory and
      notifications per OS, session paths under the user profile. Windows
      cross-built on Linux with cargo-xwin and tested on a real PC; macOS
      needs a real Mac to test before it is called supported. Port waves 1
      and 2 landed 2026-10-18 (platform modules, the Windows cross-build
      script, the macOS check script, the Windows icon); wave 3 filled in the
      Windows and macOS platform modules, and every row of
      `desktop/src/platform/mod.rs` has real code on all three systems. Kennel has
      run on a Mac and a Windows PC; what is left to test there is in the launch
      checklist. The symlink test in `src/launch.rs`
      (`discover_codex_matches_canonical_cwd`) runs on every system now
      (`platform::symlink_dir`).
- [x] **Custom shortcuts**: platform default keymaps plus a user keymap file
      that overrides them and reloads live; the key sheet and keycaps show the
      keys actually bound. A rebind screen in settings later. The registry,
      the macOS and Windows default tables and keys.json (read again when the
      window comes back or settings opens) landed 2026-10-18; the rebind
      screen in settings landed 2026-10-20 (fe17ad9).
- [x] **New app icon** (landed 2026-10-18): the "pane stack" concept, three
      cascading terminal panes with a status dot, on a graphite squircle.
      Replace kennel.svg, the PNGs and the welcome mark, with a hand-tuned
      16 px version.
- [x] **Packaging for launch** (landed 2026-10-18; a772639, cdd128a, 1695f4b,
      61c51b1): .deb, .rpm, AUR PKGBUILDs (kennel-bin, kennel-git), AppStream
      metadata, release script, third-party licenses, issue and PR templates,
      `--version`. Submitting to the AUR is in the launch checklist.
- [ ] **One-line install on every OS**: `curl -fsSL .../install.sh | sh` on
      Linux and macOS and `irm .../install.ps1 | iex` on Windows, each
      downloading the prebuilt build for that system from GitHub Releases,
      checking it against SHA256SUMS, and installing for the user, no sudo.
      Proper installers after launch: a Homebrew tap and a signed .dmg on
      macOS, an Inno Setup .exe and winget on Windows. A macOS release build
      needs a Mac (or a macOS runner).
- [ ] **Build the roadmap below** in waves, most important first.
- [x] **Images in any session** (landed in wave A): image paths in output preview on hover
      and open in a quick-look viewer; `[Image #N]` in a Claude tab opens the
      pasted image from the session file (read-only); an images strip per tab.
      Inline images inside Claude's own chat need the CLI to send them.

- [ ] **The native look on a real screen** (ui-native; unit and headless
      tested only, no window was opened and no screenshot taken). The
      makeover is in CHANGELOG 0.1.0; what each surface needs looked at,
      with its `KENNEL_DEMO` steps, in Kennel's theme, kennel black, nord, a
      light theme and a high-contrast one, at 1x and 2x, on a Mac, a
      Windows PC at 100, 125 and 150%, GNOME and KDE:
  - **Everywhere.** The system font (SF Pro at 12 on a Mac, Segoe UI,
    the Linux desktop's sans) and whether `style::small_width` still sizes
    badges and counts so nothing cuts late outside SF Pro; the 1.5 px icon
    strokes at 12 px on a 1x screen; figures of one width holding the awake
    count, ages and tallies still. The edge ring on kennel black (the
    overlay is 8% off black) and the outer ring of a light popover on a
    white pane; the 0.40 / 0.16 scrims still lifting a dialog. Focus rings
    only in the key window (`settings,press=tab`, then the window behind
    another app). Whether a menu, dialog or `find=...`, `find-close` closing
    in one frame reads as abrupt anywhere. Motion on a real GPU: toasts,
    folders unfolding, the workspace slide, the split's ring, the switch's
    slide and the segment glide, and CPU at rest with settings open. On a
    1x screen, where `stroke(1.5)` rounds to 2 px, whether the waiting
    ring, the asleep ring and getting started's circles look heavy; the
    12-spoke spinner (`busy`) at 1x and its CPU (`.claude/bench/run.sh`).
  - **Window and island.** No square corners poking past the island's
    curve, single and split, while a tab starts, wakes or has files held
    over it, and with a program that paints its own background (OSC 11);
    the island's edge on kennel black. On a Mac: a click on a tab row, a
    header button or the path in the top 28 px is immediate and never
    moves the window, a drag from the empty header or the gap above the
    island does, a double click follows System Settings › Desktop & Dock,
    tab drags still reorder, and "Kennel is already running" moves from its
    top 40 px. On GNOME, X11 and Windows a drag from the header still moves
    the window. The title "name — Kennel" in the Dock or taskbar, Alt+Tab
    and the GNOME overview with a long name.
  - **Sidebar.** One-line rows, `two-line-rows`, `select=1`,
    `drag-to=t2:4:20`, `rename` and a note edit on a one-line row, and with
    `background` (gray name, buttons and picked edges, back on return).
    Whether the lifted open row reads on kennel black; the hover buttons
    swapping in with nothing covering the name; the divider's line only
    under the pointer and in the accent while dragged; the jump field as a
    field pill; in a sidebar too narrow for the workspaces strip, the
    workspace button as a raised pill; the amber waiting pill beside the
    ring (`blocked=1`, `busy`); a narrow sidebar's header.
  - **Pane header and terminal.** The 12 px medium name and sans path, a
    long path shortening before the status, the 24 px buttons 2 px apart,
    `more-menu` hanging from its button. Terminal columns evenly spaced at
    125 and 150% and on a Mac at 1x and 2x, box drawing (Claude's frames,
    `htop`) with no seams, images placed by programs that read the cell
    size, `scroll=40`'s badge centered in its pill, the find bar's field.
  - **Buttons, fields and controls.** Every settings page (segments,
    switches, stepper, chips, fields, buttons), `new-tab` (run choice, the
    race and worktree switches' tooltips), `quit` (the solid strong answer
    and the ring on both answers; on Windows the main button first, and
    left / Shift+Tab and right / tab moving the ring), the accent swatches'
    ring, a sleeping tab's card (large buttons), icon buttons' 12 px icons
    in round faces, a tooltip's caps on a Mac (`⇧` `⌘` `T`). The red ring
    on a field that won't do: `new-tab,folder=~/nope`, the environment
    form, `account-add-form=!,account-submit`, `prompt-bad`, `watch-bad`.
    The recessed wells with no border (a confirm's quoted command, a card's
    last lines, the pick up list, quick look): whether they still read as
    wells in a light theme.
  - **Composer.** `composer` and `compose=...` on a wide and a narrow pane:
    Send or Queue as the primary button with `enter` in its tooltip, Close
    with `esc` only when the pane is wide enough, and the status line
    keeping its room.
  - **Menus.** `menu` and its arrow keys, `account-menu`: the solid accent
    line with everything in the accent's text color, the red line for
    close and delete, keys as quiet text; 24 px lines on a Mac against the
    system's own.
  - **Dialogs, palettes and sheets.** `quit`, `new-tab`, `picker`,
    `library`, `workspaces` (the quiet numbers, the medium name on screen),
    `switcher` with no tabs (the quiet "New tab" key), `inbox`, `help` wide
    and narrow and `help-filter=zzz`, `hand-off=...` (the quiet "New line"
    key over its brief).
  - **Tooltips.** The 800 ms wait, then at once along a row of sidebar
    buttons; that the box 18 px below the pointer clears the arrow on
    Windows and GNOME cursors; a long one wrapping at 320 px with its key on
    the first line. They still open at the pointer, not the control's
    bounds, which gpui-pre 0.3.9 can't do.
  - **Toasts and the inbox.** `toast=Copied_path`,
    `error=Couldn't_save_your_tabs:_the_disk_is_full` with the pointer on
    it and after `copy-toast`, `slept=...`, `toast-busy=Removing_worktree`,
    `toast-warn=api_is_using_5_GB`, `toast-focus`, `away-for=15`; whether
    the 14 px icon is big enough beside 12 px text, the medium lead reads as
    a title, the close cross lines up with the first line, a fourth toast
    never sends an Undo away and a new toast never flashes in and out.
    The stack: `toast-stack` (the newest in front, two older ones peeking
    8 px above it, narrower and dimmer), `toast-stack,toast-fan` (every
    toast whole, 8 px apart), `toast-stack,toast-swipe=-48` (the front one
    part way out, fading); with `KENNEL_SLOW=10` the fan and fold halfway.
    By hand on a real screen: pointing at the stack fans it without a
    flicker when moving between toasts, a swipe follows the pointer and a
    flick throws it, a short swipe springs back, a click on Undo after a
    swipe that came back does nothing, and the shadows of the peeking toasts
    read as one pile in a light and a dark theme.
    `attend=0:waiting,attend=1:finished,inbox` then `inbox-read`.
  - **Settings.** `settings` (the nav's 14 px icons beside the 16 px header
    icon; the card shadows on kennel black and on a white theme; whether the
    quieter section titles read as titles), `settings-at=keys` with
    `key-list,key-list=enter`, `settings-at=agents`, `settings-at=accounts`,
    `settings-at=terminal,font-list` with many fonts installed (only
    "Default" is there headless), and a new tabs run that wraps.
  - **Accounts and races.** `accounts` with two or three accounts,
    `accounts-found`, `account-add-form=`, `account-rename=NAME`,
    `space-account`, `space-account-step=2`, `new-tab` with
    `race,race-add,race-add`, and `compare`, `compare-open`,
    `compare-file=1`, `keep`, `tidy` after a real race. Judge whether the
    settings row with five controls is too busy at 960 px, and whether the
    lane rows' buttons should show only on the chosen row.
  - **New tab dialog, who wrote this, commit by session, usage.**
    `new-tab,more`, `new-tab,more,more-filter=zzz`, `new-tab,folder=~/`
    and its list, `new-tab,worktree`, `new-tab,new-tab-place`, `who`,
    `who,who-file=PATH:LINE` and `down`, a file dragged over it,
    `who-commits` and `signoff`, `usage` with `limits=42:91` and
    `share=0:12:3`, and the meter. Whether the raised commit cards read on
    the overlay, and the popover's 24 px lines on a Mac beside its bars.
  - **Undo's timeline.** `keep-copy`, `timeline`, `timeline-down`,
    `timeline-pick=src/main.rs`, `timeline-remove`, `timeline-enter`,
    `timeline-state=reading`, `planning`, `restoring`, `failed`,
    `unreadable`, and `timeline-turn`. Whether the colored group headings
    read as headings, the ghost "Copy as Markdown" is found, and paths cut
    from the start fit at 960 px and in a narrow window.
  - **Picker and library.** `scanning,picker`, `scanning,library`,
    `picker,picker-down=3`, `picker,inside,query=the`,
    `library,library-more`, `library,library-usage` while it reads, and a
    `file:` query. Whether the 24 px preview buttons read as clickable and
    the round ends on the 4 px day bars at 1x.
  - **First run and empty states.** `welcome-agents=both,welcome-sessions=8`,
    `welcome-agents=none,welcome-sessions=0`,
    `welcome-agents=both,welcome-sessions=0`, `accounts-found`, an empty
    workspace (`new-workspace=Work`, then `workspace=1`), `fresh`,
    `learn=new-tab`, `echo=new-tab`, `chapter=safety`, `corner-fold`, and
    `tip=` each tip, also in a narrow sidebar. Whether the echo pill reads
    as "this key" and the tips' key text is bright enough.
  - **Mini window, peek card, All keys, prompts and watch.**
    `mini,blocked=1,working=2,finished=3` and `mini` with nothing to list,
    `peek-tab` with the modifiers held and `peek-tab=1` on a sleeping tab,
    `watch` and `watch-bad` on a shell tab, `prompt-add`, `prompt-bad`,
    `settings-at=agents`. The mini window's own frame (1 px edge, 6 px
    corners) on each system, whose corners are the system's.
- [ ] **Input methods on a real screen (sc-nf-ime)**: composing in a
      terminal (terminal/ime.rs: the marked text underlined at the cursor,
      the converting clause underlined 2 px, a caret inside it, candidates
      at the caret's cells, nothing sent until committed, keys held back
      while composing, unmarkText commits what stands) and in fields
      (gpui-component's input, ui/ime_tests.rs) are unit and headless
      tested only. Type on a Mac with Pinyin, Kotoeri (convert with space,
      move between clauses), 2-Set Korean and a dead key (⌥E, e), in
      a shell tab, Claude's prompt and the switcher; then on Linux (fcitx5
      or ibus) and Windows (Microsoft Pinyin, IME pad). A composition that
      runs past the grid's right edge is drawn on one line past it, not
      wrapped.
      Check too: `cmd+1` to another tab mid-composition and back drops
      the composition and enter and `ctrl+c` work at once; `ctrl+c` pressed
      while composing, which the input method passes on without
      committing, is held back.
- [ ] **The native look, left to do** (no screen needed): drop
      `Tokens::bg_elevated`, which nothing outside theme.rs's tests reads
      now; give the reference script that `tokens_match_the_reference_script`
      names the new planes in its text floors; a token for the accent tint
      on a chosen row in a list with the keys (`selected_focused` drops
      nord's names to 4.38:1, so it isn't used); group labels in menus once
      a menu has groups that need them; tab through the welcome's buttons,
      which the keyboard focus design doesn't cover yet. Owner's calls
      still open: kennel dark's and kennel light's accents, and vibrancy.
- [ ] **Native look, planes and edge rings (ui-wp1)**: check on a real
      screen (headless and unit tested only). New tokens in `theme.rs`:
      `raised`, `field`, `overlay`, `knob` (the planes, 5/6/8/20% of the
      text color in the dark, near white in the light), `track`, `edge`,
      `selected_focused`, and `accent_hover` now a 12% step toward the
      text color. Every `Tokens::shadow` stack starts with a one-pixel edge
      ring (inside in the dark, outside in the light) and has at most four
      layers; `Elevation::Inset` is new and the white rim is gone. Menus,
      dialogs, the palettes, tooltips, toasts, the dragged tab, cards and
      the pane preview lost their CSS border, and one scrim (0.40 dark,
      0.16 light) replaced the quick one. Look at, in Kennel's theme,
      kennel black, nord and a light theme: `menu`, `picker`, `settings`,
      `quit`, `help`, `toast=...`, a tooltip, a tab drag, the narrow
      window's floating sidebar and the terminal's scroll badge. Judge
      whether the edge shows on kennel black (overlay is only 8% off black)
      and whether the light popover's outer ring reads on a white pane.
      Still to move to the new planes (other packages): input wells
      (`bg_inset` to `field`), the segment thumb (`knob` with
      `Elevation::Inset`), settings cards and the remaining `bg_elevated`
      callers, then drop the two aliases. The reference script that
      `tokens_match_the_reference_script` names needs the new planes in
      its text floors too.
- [ ] **Native look, controls (ui-wp2)**: check on a real screen (unit
      tested only; no screenshots were taken). `controls::Size` is a
      four-step ladder (`Size::ladder`: 20/6/4/11, 24/8/4/12, 28/10/6/12,
      32/12/8/13 px height/pad/gap/text, icons 12/12/14/16), `button()` and
      `key_button()` default to medium (28, was 32), the pane's cards use
      large. Buttons are pills in `Type::Control` (12/16 medium), with no
      pointer and no pressed fill; Secondary is `raised` with the raised
      stack, Ghost rests in `text_muted` and lifts to primary over `track`,
      Danger hovers on the new `danger_hover` (20%, never solid; solid only
      for the confirm dialog's strong answer), disabled is the whole button
      at 0.5. `key_button*` draw no cap: the key is in the button's tooltip
      (`switch_row` too). Keycaps are one 16 px cap per key (Mac modifier
      runs split into one glyph each), hover fill, no border, `Type::Label`.
      Fields are 28 px pills on `field` with the raised stack and a 1 px
      focus ring (no glow; `focus_glow` is gone, the tab rename field moved
      to `field_shadow`), `area_frame` for multi-line ones. The focus ring
      is 2 px with no gap (a 1 px line in the text color first round a
      filled accent control, `button_ring` for the confirm answers and the
      key changer's reset, which draw it as a child); the accent swatch
      keeps its 4 px gap; icon buttons draw it inside their 28 hit area
      round the 24 round face. Segments, the stepper and the run choice
      sit in `track_well` on `track` with a `knob` + `Elevation::Inset`
      thumb; `SLIDE` is now `KNOB` (0.16). Switch 28x16, knob 12 with the
      raised stack, no stretch (`SWITCH_PRESS` and `switch_knob_shadow`
      are gone). Checkbox 16, radius 3, on `field`. Badges 20 tall, pad 8,
      `Type::Label`; chips 24 pills, raised. Popovers radius 8. Look at:
      `settings` (every page: segments, switches, stepper, chips, fields,
      buttons), `new-tab` (run choice, race and worktree switch tooltips),
      `quit` / a confirm (Md buttons, the solid strong answer, the ring
      with its line on both answers), the accent swatches' ring,
      the sleeping tab card (large buttons), the sidebar and pane header
      icon buttons (12 px icons in round faces), a tooltip's caps on a Mac
      (`⇧` `⌘` `T`), and kennel black and a light theme for the field
      edge. After the review: the hand-drawn controls lost their hand
      pointer and pressed fill too (the run choice cells, "More agents"
      and the pane card's "Every session", whose keys moved to their
      tooltips, the pane's path, account badge and new output pill, the
      accent swatches and theme cards, the usage meter, the workspace and
      inbox buttons, race's lane chips, getting started's header and
      replay, "N more files", the peek card); the
      find bar's field keeps its edge and focus ring (it had dropped both)
      with a 12 px search icon, and its quiet arrows draw 12 px like the
      live ones; `button_ring`'s line has a unit test. Left for the rows
      package (ui-wp3, which has them): the pointer and press of the rows
      and lists (`controls::row`, the sidebar's and tab rows, the
      palettes', library's, timeline's, who wrote this's, accounts',
      elsewhere's, help's and the new tab dialog's lists). Still open:
      footer and field `hint()`s (the composer, the hand off brief, the
      key palette, the sleeping tab card's actions; the new tab dialog's
      went in uis-newtab-who and the peek card's in uis-mini-peek-help),
      and the wells still on `bg_inset` (quick look, cards' log, pick up,
      confirm's quote, spots, workspaces,
      race). The plan's Ghost "active = knob + Inset" state isn't built,
      since nothing calls for it yet. `icon_button_sized` has no caller
      outside controls.rs now. Owner's call: Danger stays solid for the
      confirm dialog's strong answer, where the plan said never solid.
- [ ] **Native type and icons (ui-wp7)**: check on a real screen (unit
      tested only). The interface is in the system font
      (`platform::fonts::ui_families`: gpui's `.SystemUIFont` on macOS and
      Windows, the desktop's sans on Linux from `XDG_CURRENT_DESKTOP`, used
      only with a medium face of its own) and Funnel Sans is only the
      wordmark (`Type::Wordmark`, Medium only; Regular, SemiBold and Bold
      are gone). `Type`: Body, BodyStrong, Small 12/16; new Control 12/16
      Medium (buttons, segments) and Caption 11/14 with tabular figures
      (ages, counts, sizes); Title and Heading 13/18 Medium; Display 15/20;
      Prose 12/20; Search 13/18; keycaps and badges Label (11 Medium sans).
      gpui-kit's Lucide icons load with a 1.5 stroke (`assets::thin`), and
      Kennel's own Lucide copies are 1.5 too. Look at: SF Pro at 12 on a
      Mac at 1x and 2x, Segoe UI on Windows, GNOME and KDE; whether the
      1.5 strokes are too faint at 12 px on a 1x screen; that tabular
      figures hold the awake count and the palette tallies still. Badges,
      counts and the 11 px figures are sized before layout by
      `style::small_width` (capitals, M and W, and figures counted at what
      SF Pro Medium draws, so they never cut late); check it holds for
      Segoe UI and the Linux sans. Left to the packages that own them: the
      tab row's second line still mono apart from its memory figure and
      timer (ui-wp3), and icon sizes per button size (ui-wp2). Tab names
      in rows and the pane header are measured at `UI_12` (6.5 px a
      letter) for the full-name tooltip and the path's room. Outside
      `ui/`, the find bar's count, the image preview's size and the
      terminal's "lines up" badge are in the caption too (the badge
      shaped by hand with `style::sans` and tabular figures): check the
      badge sits centered in its pill.
- [ ] **Native look, accounts and races (uis-accounts-race)**: check on a
      real screen (unit and headless tested only; no window was opened).
      Settings › Accounts: each row's buttons line up down the card
      (`Room` keeps an invisible, keyless "Use for new tabs" and an
      `icon_button_slot` for remove), "New tabs" is a `badge`, "Open a tab"
      and "Add account…" are Secondary, found folders are rows with "Add"
      and "Add all"; the form's agents are a `segmented` choice
      (`SlideKey::AccountAgents`), its submit is `button_off` until the
      name works (`account_clash` when adding, `rename_clash` when
      renaming, said under the field as you type), an error edges the field in `danger`. The account list
      is `controls::row`s with a check in a reserved slot for the one in
      use, paths in mono, and the two "…" rows below a hairline. The tab's
      account submenu's "On X" line has a check and reads in
      `text_secondary` (`Item::says_where`). The race lane's agent is
      `controls::cycle_button` (raised pill), its remove an icon button
      with a reserved slot; the compare view's lane rows have state
      badges, a tally in the foot, colored `+a -r`, an `empty_state` for a
      diff error, and `key_button_off` for keep and remove. Look at, in
      Kennel's theme, nord and a light theme: `accounts` with two or three
      accounts and `accounts-found`, `account-add-form=`,
      `account-add-form=!,account-submit`, `account-rename=NAME`,
      `space-account`, `space-account-step=2`, `account-menu`, `new-tab`
      with `race,race-add,race-add`, and `compare`, `compare-open`,
      `compare-file=1`, `keep`, `tidy` after a real race. Judge whether the
      settings row with five controls is too busy at 960 px, and whether the
      lane rows' buttons should show only on the chosen row.
- [ ] **Native look, rows and the sidebar (ui-wp3)**: check on a real screen
      (unit tested only; no window was opened). Sidebar tab rows are two lines
      by default (sidebar-five); `two_line_rows: false` in `desktop.json`
      (Settings › Tabs › "Show a second line on tab rows") makes them one line,
      `H_TAB_ROW_ONE`. On one line the end of the row holds the runaway mark,
      "queued" or a limit stop, "Braked", the timer and the program's
      mark (no uncommitted count: git isn't run for it) (the share, note, "Cut off" and what a waiting agent asks are
      second-line only); the row keeps 50 px there for the sleep and close
      buttons, which swap in on hover (no gradient, nothing covers the name).
      The open row and every list's chosen row are `controls::lift` (selected
      fill + `Elevation::Inset`) instead of `accent_bar`, which is gone.
      `selected_focused` is not used: in nord the name on it falls to 4.38:1 and
      Kennel's dark themes' muted words to 2.4:1, so the tint waits for a token
      that keeps the floors; picked rows still carry the accent. `text_primary`
      now also reads on the selected fill over the chrome, pane and overlay
      (Tokyo Night Day, Everforest Light and Solarized Light came out a little
      darker). `H_ROW` and `H_LIST_ROW` are 28, `H_SECTION` 24 with 12 px medium
      labels, sidebar rows 2 px apart and groups 12. Sidebar rows and folders
      fill nothing under the pointer; content rows keep the hover fill but lost
      `.active` and the hand cursor, the timeline's, the new tab dialog's folder
      and "More agents" lists, the usage popover's and the lessons' rows
      included (the race dialog's lane stepper is a button, so it keeps both for
      WP2/WP4). The footer's jump field lost its keycap (the key is in its
      tooltip), the sidebar divider is invisible at rest, strong on hover and
      accent while dragged, and status glyphs, chevrons and the asleep ring sit
      in a 12 px slot. Look at, in Kennel's theme, nord and a light theme,
      window in front and behind (`background`): the sidebar with a few tabs,
      `two-line-rows`, `select=1` (picked rows beside the lifted open row),
      `drag-to=t2:4:20`, `rename`, a note edit on a one- line row, `picker`,
      `settings`, `inbox`, `help`, `who`, `library`, `timeline`, `new-tab` with
      its folder list open, the usage popover, and the theme cards in Settings ›
      Appearance and the onboarding theme picker (their mini sidebar lifts its
      open row too). Judge whether the lifted pill reads on kennel black and
      whether 28 px palette rows feel cramped with badges. After merging with
      ui-wp7: the second line stays mono 12 apart from its memory figure and
      timer (Caption); the plan wants 11 sans with mono only for path and
      branch. Section labels use `Type::Small` + medium, and the mini window
      keeps two-line rows. Still open: the getting-started disclosure and "Show
      getting started again" keep the hand cursor and press fill that "More
      agents" lost; and `controls::switch_row` keeps both as a whole-row
      control.
- [ ] **Native look, undo's timeline (uis-timeline-undo)**: check on a real
      screen (headless tested only; no window was opened). The timeline is a
      full sheet now (`Frame::sheet`), so every state is one size. A copy's
      row is two lines, 48 px (`H_MOMENT_ROW`): what was about to happen
      with its time at the right, then the signed tally; no row answers the
      pointer while a preview is up. The files are grouped under "Deleted
      since", "Changed since" and "New since" headings with counts (no badge
      per line); headings and rows are all 28 px, which also stops the rows
      drawing 4 px into each other since `H_SECTION` became 24 (uniform_list
      measures its first row). A new file's box is drawn at half strength
      until "Also remove" is ticked. "Copy as Markdown" is a ghost small
      button by the copy's name; the footer holds "Undo this turn…" and the
      restore button, which stays at half strength with nothing to put back.
      Reading and comparing show the library's spinner (counted in
      `spin_wanted`), restoring says so in the footer with Back and the
      button off, and a plan that failed shows an empty state with why.
      Look at, in Kennel's theme, nord and a light theme: `keep-copy`,
      `timeline`, `timeline-down`, `timeline-pick=src/main.rs`,
      `timeline-remove`, `timeline-enter` (the preview),
      `timeline-state=reading`, `planning`, `restoring`, `failed` and
      `unreadable`, and `timeline-turn` on a turn's last copy. Judge
      whether the colored group headings read as headings, whether the
      ghost "Copy as Markdown" by the title is found, and whether paths cut
      from the start fit their rows at 960 px and in a narrow window (the
      room is worked out from the sheet's width and mono's 7.2 px).
- [ ] **Native look, menus, dialogs, palettes, settings, toasts, tooltips
      (ui-wp4)**: check on a real screen (unit tested only; no screenshot
      was taken on this branch). Menus: a highlighted line is a solid
      `accent` fill with `accent_fg` on everything (`danger` and
      `danger_fg` on close and delete lines), lines `platform::window::
      MENU_LINE` tall (24 on a Mac, 28 elsewhere), 12 px text, radius 4,
      widths 224 / 176 growing to 480, no hand cursor, no pressed fill.
      Dialogs: `W_DIALOG` 448, confirm `W_CONFIRM` 384, 16 px padding (12
      under the buttons), footer 16 below the body. Palettes: `H_SEARCH`
      44 (also every sheet header), `TOP_PALETTE` 0.10, footers keep the
      count and `quiet_action`s only (picker's scope and library, the
      library's scope); the keys that were only in footers went to All
      keys (inbox `s`/`r`, race `enter`/`k`, images `left`/`right`).
      Settings: pages on `bg_chrome`, runs of rows on `raised` cards
      (radius 8, `edge` sides, dividers inset 12), rows 44 with a 24 gap,
      no accent bar in the nav, foot actions as ghost buttons with the key
      in the tooltip. Toasts: radius 12, padding 12, an 18 px close button
      in a reserved top right slot. Tooltips: 800 ms, then 0 while one is
      up or for 400 ms after (`controls::tooltip_delay`; one window redraw
      when the warm spell ends), the box 18 px below the pointer's tip.
      Look at `menu` and its arrow keys, `quit`, `new-tab`, `picker`,
      `library`, `spaces`, `inbox`, `settings` (dark, light, kennel black),
      `toast=...` with the pointer over it, and a row of sidebar buttons
      for the warm tooltips. Judge: 24 px menu lines on a Mac against the
      system's own; whether the 18 px drop clears the arrow on Windows and
      GNOME cursors; the settings cards on kennel black (raised is 5% off
      black) and on a white light theme. Not done here: group labels in
      menus (no menu has groups that need one); anchoring a tooltip to its
      control's bounds, which gpui-pre 0.3.9 can't (it places tooltips at
      the pointer); the pane cards' and composer's key hints (other
      packages).
- [ ] **Native look, inbox, toasts and tooltips (uis-inbox-toasts)**: check
      on a real screen (unit and headless tested only; no window was opened).
      Toasts: `H_TOAST` 40 (12 + the 16 px line + 12), icon `ICON` 14 in a
      line-tall slot, 8 px to the text, the action `Size::Sm` ghost and the
      close button `controls::icon_button_revealed` (`Size::Xs`, round,
      shown on the toast's hover or keyboard focus) both centered on the
      first line and hanging into the padding; a lead with a second part is
      `BodyStrong`; "Copied" is a check and the word in the button's place,
      not `button_off`. The stack's insets are named (`TOASTS_INSET`,
      `TOASTS_FOOT` in workspace.rs). Inbox: unread names Medium (was 600),
      read names `text_secondary`, the chosen row's age `text_secondary`,
      the news dot's size and inset named, and "Mark all read"
      (`quiet_action`, `r` in its tooltip) in the foot while anything is
      new. Tooltips: `W_TOOLTIP` 320, text wraps, the row is laid out from
      the top (`items_start`) and the keycap centered on the first 16 px
      line, so the key stays on the first line. New KENNEL_DEMO steps `toast-busy=TEXT` and `toast-warn=TEXT`.
      Look at, in Kennel's theme, kennel black and a light theme:
      `toast=Copied_path`, `error=Couldn't_save_your_tabs:_the_disk_is_full`
      with the pointer on it and after `copy-toast`, `slept=...`,
      `toast-busy=Removing_worktree`, `toast-warn=api_is_using_5_GB`,
      `toast-focus` (the ring on the action and close), `away-for=15`, and
      `attend=0:waiting,attend=1:finished,inbox` then `inbox-read`. Judge
      whether the 14 px toast icon is big enough beside 12 px text, whether
      the medium lead reads as a title, that the close cross lines up with
      the first line's middle, and that a long error's tooltip wraps
      cleanly (gpui lays it out; untested on a screen). Still not done:
      tooltips anchored to the control's bounds (gpui places them at the
      pointer).
- [ ] **Native look, mini window, peek card, All keys, saved prompts and
      watch (uis-mini-peek-help)**: check on a real screen (unit and
      headless tested only; no window was opened). Mini window rows are
      `H_MINI_ROW` 40 (was 48): the status mark in the sidebar's 12 px
      `status_slot`, the name in Body over the detail in Caption at
      `LINE_2`, a waiting row on `controls::washed_row` (the warm wash with
      the hover laid over it); no hairline under the header, the summary in
      12 px medium muted aligned with the marks and left out when empty,
      where the body says "All quiet" once, centered on the window.
      `mini_height` dropped the hairline and the list's top padding. The
      peek card's screen sits on `bg_pane` across the card's width (was
      left-aligned with `overlay` beside it), its empty body on `bg_pane`
      too (was `bg_inset`), the mark in `status_slot`, and the keycap
      footer with its border is one line of words (`glance::how_to_use`,
      the peek key through `keys::fill`). All keys: no `enter` / `esc`
      hints in the header, lines `H_LIST_ROW` (the comment said they
      matched menu lines, which are 24 on a Mac now), mouse lines as 28 px
      lines in the key lines' tone, keys.json's path in mono. Saved prompt
      and watch dialogs: the explanation through `dialog_body`'s
      description (Prose, muted, was Small secondary), the field 16 below
      (was 20), `controls::input_frame_failed` (a 1 px danger ring instead
      of the border swap; the new tab dialog, the env form and sets still
      swap the border), "Stop watching" on the left apart from the answers,
      the watch field in the sans (was mono). Settings › Agents' prompt
      lines: centered in 44 px with a hairline above each ("No saved
      prompts" too), edit and delete together at the end with the trash's
      face on the card's inset.
      Look at: `mini,blocked=1,working=2,finished=3` with a few tabs (the
      wash under the pointer, the 40 px rows at 1x), `mini` with nothing
      to list, `peek-tab` with modifiers held and `peek-tab=1` on a
      sleeping tab, `help` wide and narrow and `help-filter=zzz`, `watch`
      and `watch-bad` on a running shell tab, `prompt-add`, `prompt-bad`,
      `settings-at=agents`. Not done: the mini window's own frame (1 px
      `window_edge` border, 6 px corners) is left to whoever looks at it on
      each system, since the window's corners there are the system's.
- [ ] **Instant surfaces and key window rings (ui-wp6)**: check on a real
      screen (unit and headless tested only). Menus, submenus, the usage
      popover, dialogs, palettes, sheets, quick look, the find bar, the
      keyboard hints, the filter chips, the new tab dialog's folder and
      "More agents" lists and the peek card open and close in one frame:
      their fades, rises, drops and the submenu's slide are gone, with
      the code that drew them on their way out (`fx::Presence::instant`
      for the peek, no presence for the rest). Toasts, the new output
      pill, the welcome, the sidebar, folders, the workspace slide, the
      split's ring and the switch knob still move. Focus rings and a
      field's lit edge show only in the key window
      (`controls::set_key_window`, set by each window's root as it
      renders, the demo's `background` step included). Look at
      `settings,press=tab*2` with the window in front and then behind
      another app (the ring goes, the keys stay); `menu`, `picker`,
      `new-tab`, `settings`, `find=...` and `find-close` for an abrupt
      close; and the theme cards, now cached from the first frame. The
      switch's press stretch is the controls package's (ui-wp2), which
      already drops it. Judge whether a close that cuts at once reads as
      abrupt anywhere (the plan allows one 0.1 s fade at most).
- [ ] **Motion pass (ui-motion2)**: check on a real screen (unit tested
      only; no window was opened). Folding a folder slides its tabs and
      inner folders back up under its header, clipped below it and fading,
      while the rows below close up (`Flip::fold_away`,
      `Workspace::render_folding_away`); unfolding mid-fold turns them back
      from where they are. A drag's drop line glides from gap to gap at
      `SLIDE` and shows up in place (`Motion::aim_line`). KENNEL_SLOW now
      stretches the waiting halo and the switcher's jump ring as well, and
      every spring names its timing from style.rs (`TICK` moved there; a
      test in fx.rs checks it and that menus, overlays, controls, confirm
      and the picker hold no spring). Look at, with `KENNEL_SLOW=10` and
      without, in Kennel's own theme and a light one: folding a folder of
      several tabs and one holding an inner folder, near the list's top
      and scrolled; folding then unfolding at once; a long drag of a tab
      down a long list (the line should never trail the pointer) and into
      a folder's tabs (the line's indent glides); whether a click on a row
      while it slides away is noticed. Left as it was: the Elsewhere
      group's rows still just ease in and go when it folds, since its
      header is not one of the rows its glide knows.
- [ ] **Native look, settings makeover (uis-settings)**: check on a real
      screen (unit and headless tested only; no window was opened). The
      section nav has an icon per section (`Section::icon`), rests in
      `text_secondary` and lifts to primary under the pointer and where you
      are; section titles are 13 px medium in `text_secondary`, inset 12 in
      line with the words on the cards, the first level with the nav's
      title. A card's last row casts the raised stack's drops, pulled in
      by their blur so they show only under the card's foot, not beside
      its last row (`settings::card_part`); the list of keys is a list card
      (`Page::list_row`, rows 4 px in with 4 px corners) and a key being
      recorded shows an accent badge. Agents, saved prompts, sets and
      accounts are `settings::item_row`s, name over a detail line (sans,
      mono only for commands and paths), with `item_none` for an empty
      list; "New tabs" is a badge; theme cards and the welcome's accounts
      card are `raised` + `Elevation::Raised`, no border. The terminal font
      is a pop-up button (`controls::popup_button`, `popup_list`,
      `popup_line`; `W_POPUP` 200, `H_POPUP_LIST` 320) whose list opens on
      the press, with a press catcher over the sheet while it is open, and
      a wrapped segmented control is one rounded rectangle with a row's
      pill radius on its corners. Demo steps:
      `font-list`, `font-list=down|up|enter|esc`. Look at, in Kennel's
      theme, kennel black, nord and a light theme: `settings` (the nav's
      icons at 14 px against the 16 px header icon; the card shadows on
      kennel black and on a white light theme, and whether the pulled-in
      foot shadow is still enough to lift the card; whether the quieter section
      titles still read as titles), `settings-at=keys` with
      `key-list,key-list=enter` (the list card and the badge),
      `settings-at=agents` and `settings-at=accounts` (two-line rows with
      their buttons), `settings-at=terminal,font-list` (the list's place
      under its button, near the sheet's foot it moves up; its scroll with
      many fonts installed, which the headless window has none of), and a
      new tabs run with enough agents to wrap. Only "Default" is in the
      font list headlessly, so stepping through more lines is untested.
- [ ] **Native look, the new tab dialog, who wrote this, commit by session
      and usage (ui-newtab-who)**: check on a real screen (unit and
      headless tested only; no window was opened). The new tab dialog's
      field labels carry no key hints: the run row's cells name
      `select-tab-N` in their tooltips, and All keys has "There, recent
      folders and sets, or the rest of a path" (`tab`) and "There, what
      the tab runs" (`up` / `down`). The cells are all `Type::Control`;
      a missing program, "More agents" with nothing more and a missing
      agent in its list are at 0.5 opacity. "More agents" ends in its
      count (Caption), is `lift`ed while open, 12 px chevron. The folder
      and "More agents" lists' rows have `R_XS` corners in the 8 px
      popover, "N more" at `H_SECTION` in Caption. Who wrote this: the drop
      preview is a 2 px inset accent ring over the wash (the old
      `border_color` drew nothing, having no width), the picked group's
      heading has `enter` in its tooltip instead of a keycap, ages and
      counts in Caption, the side's headings are `section_label`s, removed
      rows with a session are `ringed` buttons, the reading page is shared
      with commit by session (`who_wrote::reading`). Commit by session:
      commits on `raised` cards (`R_CARD`, `Elevation::Raised`), title
      `Type::Title`, "Committing…" is `key_button_off`, the sign-off box
      0.5 while committing. Usage popover: `popover_surface` with its own
      4 px padding, blocks 8 px in, menu separators between, "Last N
      days…", the running tabs and "Sleep idle tabs" as `H_MENU_LINE`
      lines with `R_XS` corners, the last ending in `key_text`. The meter's
      bars are the default 4 px and its hover is `track`. New KENNEL_DEMO
      steps: `new-tab-place`, `new-tab-account` (the dialog's "Change"
      buttons) and `signoff` (commit by session's box). Look at, in
      Kennel's theme, kennel black and a light theme: `new-tab`,
      `new-tab,more`, `new-tab,more,more-filter=zzz`, `new-tab,folder=~/`
      and its list, `new-tab,worktree`, `new-tab,new-tab-place`, `who`,
      `who,who-file=PATH:LINE` and `down`, a file dragged over it,
      `who-commits` and `signoff`, `usage` with `limits=42:91` and
      `share=0:12:3`, and the meter. Judge whether the raised commit cards
      read on the overlay (raised is darker than the overlay in the dark,
      as the settings cards are) and whether the popover's 24 px lines on
      a Mac feel right beside its 12 px bars.
- [ ] **Islands and the title bar's drag (ui-wp5)**: check on a real
      screen (unit and headless tested only; a Mac build was type-checked
      and its tests run, nothing drawn). The panes sit on a radius 10
      island (`R_PANE`) with a 6 px gap (`ISLAND_GAP`) round it and
      between it and the docked sidebar, on the chrome color; the pane
      header lost its bottom line and the sidebar its divider: the gap is
      the resize handle, with a line only under the pointer. Every fill of
      the pane's plane that can reach the island's corners (the pane, a
      split pane, the starting and holding covers, a waking tab's held
      screen, the drop target, the split's preview scrim and focus ring,
      and the terminal's own background quad) rounds by `R_PANE` too,
      since GPUI clips only to rectangles: look for square corners poking
      past the curve, in a dark and a light theme, single and split, while
      a tab starts, wakes and has files held over it, and with a program
      that paints its own background (OSC 11) or full-width colored lines
      at the bottom. On a Mac the main window now sets
      `app_owns_titlebar_drag`: Kennel moves it from the headers' empty
      parts and the gap above the island on the first move after a press
      (`chrome::TitlePress`), never on the press, and not while a tab, a
      pane or a divider is being dragged. Check: a click on a tab row,
      the header's buttons or the path in the top 28 px is immediate and
      never moves the window; a drag from the empty header moves it; a
      double click follows System Settings › Desktop & Dock; tab drag
      still reorders; the "Kennel is already running" window moves from
      its top 40 px. On GNOME, X11 and Windows a drag from the header
      still moves the window (it now starts on the first move there too,
      except on Windows, where the system's hit test takes the press).
      Judge the island's edge in kennel black, where chrome and pane are
      only a step apart, and whether the floating sidebar over a narrow
      window should also sit on the chrome instead of over the island.
      The pane header's name is 12 px medium, its path in the sans at
      12 (its room estimated at `UI_12` a character), its memory in the
      11 px caption with figures of one width, and its
      buttons 2 px apart: check that a long path shortens before it
      reaches the status, and that the faces' spacing reads as one group
      once the controls package's square 24 px icon buttons land (the
      header's `BUTTON` still counts a 28 px hit area).
- [ ] **Native look, first run and empty states (uis-onboarding)**: check on
      a real screen (unit and headless tested only; no screenshots were
      taken). The welcome has no entrance (`Fx::welcome` and
      `welcome_chunk` are gone, and the getting started list no longer
      waits for it): it is there in one frame, the recent sessions fading
      in only when the scan brings them later. Its keycap hints are gone:
      "All keys" is a `quiet_action`, the recent rows' tooltips carry the
      whole title and `wake-tab`'s key, and with no session yet the
      "Recent" card stays, saying so. An empty workspace while others have
      tabs is an empty state (`empty_space_header`: the workspaces' icon,
      Title, Prose) without the mark, the found line or the badges. The
      accounts found card is raised (no border). Getting started and its
      tips are `R_CARD` cards; the lessons' keys are `key_text`, their
      echo a fading `accent_soft` pill, the unticked circle as wide as the
      check's drawn circle; a tip's key and words are one `StyledText`.
      Look at, in a dark and a light theme and a narrow sidebar:
      `welcome-agents=both,welcome-sessions=8`, `welcome-agents=Claude,
      welcome-sessions=3`, `welcome-agents=none,welcome-sessions=0`,
      `welcome-agents=both,welcome-sessions=0`, `accounts-found`, a
      workspace with nothing in it (with one tab open, `new-workspace=Work`
      moves it into Work and `workspace=1` goes back to the one it left
      empty), `fresh`, `learn=new-tab`, `echo=new-tab`,
      `chapter=safety`, `corner-fold`, and `tip=` each tip. Judge whether
      the echo pill reads as "this key" and whether the key text in the
      tips is bright enough. Not changed: tab still doesn't move through
      the welcome's buttons (the card holds the keys and only the arrows
      and enter work there), which the keyboard focus design doesn't cover
      yet.
- [ ] **Native look, the session picker and the library (uis-picker-library)**:
      check on a real screen (unit tested only; no window was opened). The
      first scan's "Looking for sessions…" and the usage view's "Reading the
      last N days of token counts…" are `overlay::loading_state`: the empty
      state's 24 px icon box with a 16 px spinner centered in it, its Heading
      title and Prose line, so the empty state that may follow lands in the
      same place. `overlay::busy_line` ("Searching N sessions…", a `file:`
      being read, the detail pane's "Reading the transcript…") keeps the
      spinner's 12 px slot, and one after the words, so they stay centered
      before the spinner shows at `BUSY_DELAY`. The picker preview's buttons
      are `Size::Sm` ghosts 2 px apart in a 24 px header whose last word ends
      at the age column (`session_buttons` takes the size; the library keeps
      `Size::Md` beside its primary button); "Where it stopped" and the
      library detail's section labels are 12 px medium. Row lines are
      `H_BADGE` tall, the library's files and commands `H_CTRL_SM`, the
      usage view's day bars have `R_BAR` ends, the usage strip's bottom line
      is a `divider`, and a project's "N more" line shows a primary "Show
      all" (enter in its tooltip) in the detail pane. New demo steps:
      `picker-down=N` and `library-more`. Look at, in Kennel's theme, Kennel
      black and a light theme: `scanning,picker`, `scanning,library`,
      `picker`, `picker,picker-down=3` (the preview's buttons against the
      ages), `picker,inside,query=the`, `library`, `library,library-more`,
      `library,library-usage` while it reads and once read, and a `file:`
      query. Judge whether the 24 px preview buttons read as clickable
      enough, and the round ends on the 4 px day bars at 1x. The usage
      popover's "Sleep idle tabs" keycap went in uis-newtab-who.
- [ ] Check the UI revamp on the real screen: motion feel on a real GPU,
      the real esc key in dialogs, toast hover, theme switching while a busy
      tab redraws.
- [ ] Check round 2 of motion and states on the real screen, in a dark and a
      light theme: the segmented thumbs gliding (settings, library, new tab
      run choice, also wrapped onto two rows and in a bordered well), the
      switch's press stretch, the press fills on rows, badges and toasts,
      the new tab dialog's worktree row fill reaching past its column, and
      the new icon sizes (empty states at 24 px), plus CPU at rest with
      settings open. Still open from the survey: the icon sizes in the
      palette search row (overlay.rs, 16 px), the usage popover's pause and
      chevron (usage.rs), and the new tab dialog's folder list, "More
      agents" list and its button (new_tab.rs), each moved to a style.rs
      icon size.
- [ ] Check the design token changes on a real screen (none of it has been
      seen yet), in Kennel's own theme, a light theme and a high-contrast
      one, at interface sizes 1.0 and 1.5, on a Mac, a Windows PC at 100,
      125 and 150% and GNOME. `KENNEL_DEMO` steps that show each:
      `quit` and `settings` (the dialog scrim, now 40% dark and 16% light, which
      also lies under the sidebar floating over a narrow window and under
      quick look, `look`), `picker`, `help`, `inbox`, `library`, `who` and
      `timeline` (the same scrim, no lighter one now, and the three widths: 480, 640,
      960), `menu` (softer
      popover shadow, plain-width separator, 12 px submenu arrow),
      `finished` (the unseen dot in lamplight on Kennel's theme), `locate`
      (the ring in the text color, a whole number of pixels thick), `busy`
      and `blocked` (gray running dots beside the amber ring), `sleep` and
      `fresh` (the asleep ring and the getting started list's circles), and
      `toast=...` (12 px padding, the second sentence's line height).
      Things to judge: whether the 0.40 / 0.16 scrims and the edge-ring
      shadows still lift a dialog off the window; on a 1x screen (a
      Windows PC at 100%), where `stroke(1.5)` rounds to a whole 2 px,
      whether the 10 px waiting ring, the 8 px asleep ring (`marks.rs`),
      which keeps only a 4 px hole, and the getting started list's 10 px
      circle (`onboarding.rs`) look too heavy next to the 1.5 px they were;
      whether the settings
      nav's 11 px corner meets the sheet's edge; whether the library still
      fits its columns at 960 px; and whether the new tab dialog's folder
      list at 12 px mono and its 480 px width still fit.
      The new 12-spoke spinner (`busy`) at 10 px: whether the spokes stay
      apart at 1x and read as turning, and its CPU next to the old arc's
      with `.claude/bench/run.sh` (not measured yet). Left for the owner:
      kennel dark's accent (amber today, lamplight proposed) and Kennel
      light's (Catppuccin violet today, ink proposed); the marker and the
      unseen dot already keep off amber without them.
- [ ] Check the sidebar changes on a real screen (none of it has been seen
      yet), in Kennel's own theme, a light theme and a high-contrast one:
      that moving between tabs no longer shifts the open row's name (it
      stays regular weight), that the open row's sleep and close show only
      under the pointer, fading in over the end of its name as on other
      rows, and that its name and provider mark fill the line otherwise
      (a long name ends in "…" at the line's end, not before blank room),
      that a row's second line (branch, path, memory, "queued", share,
      timer) sits on one baseline in 12 px mono, and how the amber waiting pill
      looks beside the ring (`blocked=1`, `busy`). With `background` (and
      `select=1`): the open row's bar in gray, picked rows' edge in
      border_strong, the header's name and buttons in gray; and for real,
      that clicking another app does the same and coming back undoes it.
      Dragging the header's empty part and the "Kennel" moves the window
      on a Mac, on GNOME and KDE, and on Windows with its own caption,
      where the header's buttons and awake count must still take clicks.
      A double click there now does what a title bar's does: on a Mac what
      System Settings says (zoom, minimize or nothing), on Linux it zooms,
      and on Windows Kennel leaves it to the system, which treats that
      part as its caption and should maximize once, not twice.
      The awake count's digits and word on one baseline. The settings
      nav's picked section in regular weight (`settings`).
- [ ] Check the pane header, terminal and toast changes on a real screen
      (none of it has been seen yet), in Kennel's own theme, a light theme
      and a high-contrast one. The more menu (`more-menu`, and a real
      click on the header's `...`): its right edge meets the button's, its
      top sits 4 px under it, it still drops in as it opens, and "move to"
      opens its submenu to the left there; a right click on a row still
      opens at the pointer. With `background`: the header's tab name in
      gray, and for real, back to the primary text color when Kennel
      comes to the front.
      The window title as "name — Kennel" in the Dock or taskbar, Alt+Tab
      and the GNOME overview, with a long tab name. On Windows at 125%
      and 150% and a Mac at 1x and 2x: terminal columns evenly spaced,
      box drawing (Claude's frames, `htop`) with no seams, and that a
      program that reads the cell size in pixels still draws images in
      place. `scroll=40`: the "40 lines up" pill, 18 px with round ends,
      its text centered. Toasts (`done=Saved`, `slept=Put_2_tabs_to_sleep`,
      `error=Could_not_save:_disk_full`): the Undo, Wake them and Copy
      buttons centered on the first line without making the toast taller,
      their hover fill, the tooltip with the whole text on a toast with an
      action, that a third toast sends the oldest passing word away and
      never an Undo while passing word is up, and that a new toast never
      flashes in and straight out.
- [ ] Check the dialog, menu and sheet changes on a real screen (none of it
      has been seen yet), in Kennel's own theme, a light theme and a
      high-contrast one: tooltips on `bg_elevated` with an edge and the
      popover shadow (`tip`, or hovering a header button), in place of the inverted
      block, and their keycaps readable on it; menu keys as plain gray text
      at the line's end (`menu`), including a Mac's glyphs and arrow keys,
      and a disabled line's in the disabled gray; the 44 px header with its
      icon in `settings`, `help`, `inbox` and `timeline`, that the settings
      header's icon lines up with the search icon and the nav's labels and
      the search field still sits well under it, and that the keys sheet's
      subtitle, filter and hints still fit beside its title in a narrow
      window; empty states (`picker,query=zzz`, `inbox`, `help` with a
      filter that finds nothing, `timeline` with no copies) with the 13 px
      semibold title and a line that wraps at 320 px; the keys sheet's
      28 px lines and its note on the title's baseline; a tab card's meta
      line starting under the name (`sleep`). Undo's timeline (`keep-copy`,
      `timeline`, `timeline-down`):
      the rail unbroken from the first dot to the last, no line above the
      first or below the last, the picked dot in the marker color, a
      restore point's ring with no line showing through it at rest, under
      the pointer and while pressed, and the signed counts in green and red
      in every theme. On Windows, that a dialog's main button comes first
      (confirm, new tab, pick up, environment, add agent, and the sheet
      footers: a race's keep and remove, undo's restore and its preview,
      the commits from who wrote this), and that in the
      confirm left and Shift+Tab move the ring onto the left button and
      right and tab onto the right one.
- [ ] Build and check on Linux for Windows (`desktop/packaging/windows/build.sh
      clippy`), then on a Windows 11 PC (not built or seen yet): the
      window's edge in the theme's border color (DWMWA_BORDER_COLOR, from
      `Tokens::window_edge`) in a dark, a light and a high-contrast theme,
      the caption's text going gray when another window comes in front and
      back when Kennel does, and on Windows 10 that nothing changes.
- [ ] Build on Linux (`scripts/check.sh`; written on a Mac, where
      `platform/client_frame.rs` compiles and its tests pass but
      `platform/linux/window.rs` was not built), then check GNOME on
      Wayland (not seen yet): the 10 px margin with its own short shadow
      (no offset, blur a third of the margin, 32% in dark themes and 24%
      in light ones, `client_frame::lift`) and the 1 px `border_float`
      edge: check that the shadow reads as a soft lift that is gone by the
      margin's outer edge, with no gray band or hard line, and isn't too
      faint to see on a light wallpaper; every edge and corner resizes, with
      the right arrow under the pointer and the terminal's own pointer
      inside; maximized and tiled (Super+Left) drop the margin, edge and
      shadow on those sides; the window buttons follow GNOME's layout
      (`gsettings set org.gnome.desktop.wm.preferences button-layout
      'close:'` puts close at the sidebar header's start, where it takes
      the "Kennel" wordmark's place; with `'close,minimize,maximize:'`
      the three cost about 40 px more than the wordmark, so with a
      two-digit count the header drops "awake" below 285 px, the new
      folder button below 249 and the count below 221, and with two
      buttons "awake" below 255 and the button below 219, keeping the
      count: check that "Hide sidebar" and "New tab" never slide under
      the pane at 200 px, 264 px and between, with 10 or more awake, and
      that the wordmark's 42 px and the average advances the budget
      assumes are about right. The budget is worked out, not measured:
      with the wordmark and any tab open, the new folder button now goes
      below about 209 px, also on KDE and Windows), show
      restore while maximized, and
      have a hover and a press; tab reaches each window button with its
      round ring whole (2 px between them), and enter or space works it;
      a right click on either header's empty part opens the window menu,
      and on the name, the path, the memory, a mark or any button it
      doesn't; menus keep 8 px inside the margin (`menu::keep_clear`), and
      toasts and dialogs land where they should inside it; the welcome
      and a sleeping tab's card sit where they do without the frame, and
      the header's room for the name leaves out the margin, both now
      taken off the viewport (`window::margins`); with the sidebar
      floating, the pane header keeps only the room of the start window
      buttons under it, so tab reaches the sidebar's copy alone. The corners resize from 15 px along each edge but
      only inside the 10 px margin, so a press just inside the window at a
      corner goes to the terminal or the header alone: check that a corner
      is still easy to catch. Not done yet: rounded corners, since GPUI clips only to
      rectangles and the sidebar, the pane and the terminal would each
      have to round their own corner. KDE should show its own frame as before.
- [ ] Check the Mac's title bar on a real Mac (not seen yet): the traffic
      lights sit in the sidebar's header, centered in its 40 px below the
      6 px gap over the panes' island at interface size 1.0 (they are
      placed at 14, 19; try 20 if they sit high), with no AppKit strip
      above it in any theme. At the sidebar's
      200 px minimum the lights' room shrinks to 68 px, and with it a
      two-digit count (about 28 px) and the four buttons (112 px and 6 of
      padding) add up to about 214 px, 207 with one digit, so the header
      drops the new folder button below those widths: check that the
      buttons stay inside the header with 10 or more awake (and 10 or more
      selected) and that the count doesn't crowd the lights. With the sidebar hidden (`alt+s`) or
      floating over a narrow window, the pane header's name or "show
      sidebar" button starts after them instead. Dragging either header's
      empty part moves the window, a double click does what System
      Settings › Desktop & Dock says for title bars, and the header's
      buttons, name, path and marks still take clicks. In full screen the
      lights go and so does their room. Their 80 px (`title_inset`) and
      their place at 14, 19 are window pixels and don't follow the
      interface size, while the rest of the header does. At 1.5 the header
      is 60 px and the lights stay where 1.0 puts them: judge whether that
      is enough or whether they should follow the size. At 80% and 90% the
      lights' 68 px are 85 and 76 design px, which the header's budget
      counts, so at the narrowest sidebar it drops the new folder button
      and at 80% the count too (not seen yet). At 80% the header is 32 px
      tall, so lights placed at y 19 sit low. The fix is
      likely a light position that follows the size (`window_options`
      sets it once, so a change of size would have to move them too).
- [ ] Try GNOME's title bar double click setting on a GNOME Wayland
      session (built, cross-checked, not run): with
      `gsettings set org.gnome.desktop.wm.preferences
      action-double-click-titlebar` set to `minimize`, `menu` and `none`,
      a double click on the sidebar's and the pane's header minimizes,
      opens the window menu at the pointer and does nothing; on KDE or
      without a portal it still maximizes. Read once at start
      (platform/linux/window.rs); a change waits for the next start
      unless Kennel listens for SettingChanged.
- [ ] Check the Dock icon's menu on a real Mac (built, not seen yet,
      ui/dock_menu.rs): a right click lists the tabs waiting on you and
      the ones that finished, a pick brings the window up on that tab
      (opening it again when closed), new tab, plan usage and the mini
      window work, the headings and "Sleep idle tabs" with nothing to
      sleep are grey, and the list follows a tab that starts or stops
      waiting.
- [ ] Windows' jump list (the taskbar icon's right click): GPUI fills it
      from the same dock menu, each item a new `kennel-desktop
      --dock-action N`, which main.rs refuses today. Accept the flag, hand
      it to the running Kennel through the doorbell
      (`cx.perform_dock_menu_action`), open one when none runs, keep the
      list to static items (new tab, the mini window) since a list of tabs
      would go stale, then set `DOCK_MENU` on Windows. Needs a Windows PC.
- [ ] Check on a real Mac and Windows PC (built and unit tested, not
      seen): with a form or a question open, File › New tab, Help › All
      keys and the other commands that would leave it are grey (Settings…
      stays lit, since it works with the window closed, and brings the form
      forward); with the key sheet, settings, the inbox or the library in
      front they close it and run; `cmd+w` closes that sheet and `cmd+.`
      cancels a dialog. Scroll bars stay up with "Show scroll bars: Always"
      (and "Always show scrollbars" on Windows) and follow a change once
      Kennel comes back to the front. A right press on a tab, a drag to
      "Rename" and a release there renames it, on every system, and the
      pane's `...` opens on the press.
- [ ] Check the Mac's menu bar on a real Mac (not seen yet): File, Edit,
      View, Window and Help each show the item's key from keys.json (and
      follow a change to it after Kennel reads keys.json again), grey out
      where the key would do nothing (find outside a terminal, undo, redo
      and cut outside a text field, copy, paste and select all outside
      both, everything with the window closed), and do what the key does;
      that Edit › Copy, Paste and Select all work in a text field and in a
      terminal, and Undo, Redo and Cut in a text field. Whether
      AppKit adds its own "Enter Full Screen" to View, as it may for a menu
      by that name (if it doesn't, View needs its own "Enter full screen",
      on the `full-screen` key's ToggleFullScreen; `ctrl+cmd+f` already
      fills the screen without it),
      and whether Help gets the system's search field. The items are in
      sentence case, unlike most Mac apps: the owner's call. Edit's "Select
      all" and "Clear to start" are built (keys.rs `select-all`,
      `clear-screen`) and not seen on a Mac yet.
- [ ] Try the Mac's terminal keys on a real Mac (built and unit tested,
      not pressed yet): `cmd+k` in a shell tab leaves the prompt at the top
      with nothing to scroll back to, and in a Claude tab, a Codex tab and
      any other agent that draws in place on the main screen, whether it
      draws itself again at once or only at its next change, and whether
      that change lands at the rows it remembers, below the moved prompt,
      and garbles the tab (if so, sending it `ctrl+l` too, as some
      terminals do, or leaving those tabs' screens alone); `cmd+a` then
      `cmd+c` copies the scrollback; `cmd+backspace`, `cmd+left`,
      `cmd+right`, `option+left` and `option+right` do what they say in
      zsh, bash, fish, Claude and Codex, with "Use option as meta" off and
      on; in vim `cmd+left` goes to the line's start, and in tmux
      `option+left` still reaches an `M-Left` binding. Linux's `ctrl+shift+l`, `ctrl+shift+a` and
      `ctrl+shift+backspace` the same on the Linux machine. Windows has no
      default for these yet: find free keys there, if testers ask.
- [ ] Check resizing on the real screen (TESTING.md 30): drag the window's
      edge for a few seconds with Claude busy in the open tab and two more
      Claude tabs awake, and look for copies of its screen in the
      scrollback, then switch tabs and check each fits and redraws once.
      Also check, with `child_size::GAP` set to a few seconds in a test
      build, whether Claude garbles its screen while it knows only the old
      width, which is the reason the gap is kept short. Nothing tests how Kennel's own glue drives the wait (`set_size`,
      `wait_for_child` and `came_into_view` in `terminal/mod.rs`, the
      `in_pane` check in `ui/pane.rs`, the `GridChanged` arm in
      `ui/tabs.rs` that leaves hidden tabs alone), only the timing in
      `terminal/child_size.rs`, so that hidden tabs hear nothing during a
      drag is untested. Not tried on Windows, where ConPTY redraws
      at the size it was told while Kennel's grid may already be another.

- [ ] Check on the real screen: a notification click and a second launch
      bring the window up. On niri this relies on
      `debug { honor-xdg-activation-with-invalid-serial }` in the niri
      config; without it the window stays where it is.
- [ ] **Raise the window on niri without the debug flag** (S, bug): tabs no
      longer get Kennel's launch token (`XDG_ACTIVATION_TOKEN`,
      `DESKTOP_STARTUP_ID`, stripped in `src/launch.rs`), but Kennel still
      raises its own window from a notification click or a second launch
      with no valid serial, so niri ignores it unless the flag above is set.
      What the user gets: the window comes up on niri as it does elsewhere.
      Needs a fresh activation token for each raise (the notification's
      `activation-token` signal, or the second launch's own token passed
      over the doorbell), tried on niri.
- [ ] Check on the real screen, with a real Claude: searching inside finds what a
      running session just wrote, a session started while the picker or library is
      open is searched, and the library narrowed to a project before it is grouped
      keeps its rows without blinking. A second "waiting on you" right after you
      answered, from the tab or from the inbox, notifies. The past-the-cap counts
      ("3 of the newest 1145 sessions said it") are tested only on generated sessions.
      Linux and Windows still need `scripts/check.sh --all` for these changes.
- [x] **Drag a folder anywhere in the sidebar** (M, bug, 37df588): dropping a folder
      between tabs that aren't in a folder doesn't work properly; today folders
      only reorder among themselves (`folder_drop`, `move_folder`), and loose
      tabs always sit below them. A folder should drop anywhere a tab can:
      between loose tabs, above or below other folders, first or last. It lifts
      as one block with its tabs, a line shows where it lands, and the mixed
      order is kept in tabs.json after a restart. Test folded and unfolded
      folders, the first and last place, a drop back where it started, and
      dropping next to pinned tabs (those stay on top).
- [x] **Folders inside folders** (M, 37df588; checked in headless screenshots, not yet
      by hand on the real screen): drop a folder onto another folder's header
      to put it inside; drag it out to take it back out. Folding the outer one
      hides everything in it, and its unread count and status include the inner
      folders' tabs. Deleting a folder that has folders in it asks what happens
      to them, the same as for its tabs. Stored as an optional parent on each
      folder in tabs.json, so an older Kennel still loads the file and just
      shows the folders flat. Inner folders show in the tab menu's "Move to"
      list and the multi-select move, and indented so the nesting reads at a glance.

- [ ] **Faint black specks in text while the window is focused.** They go away
      when the window loses focus. Need a zoomed screenshot to find which cells.
      Suspects: Claude's own cursor/input box redrawing on focus-in, or the
      block cursor's glyph.
- [ ] Before launch, on the real screen (niri): drag a file from a file
      manager onto a tab (only X11 drops were tested), click the awake count
      twice (the popover should close, not reopen), and run
      `scripts/bench.sh --other <process>` against a real app.
- [x] The tab menu has the same outside-click catcher as the usage popover
      had: clicking its own button while it is open may reopen it. (It now stops
      the click, as the popover's does.)
- [ ] **Terminal fidelity on a par with the best native terminals** (decide the approach first, see
      "Terminal engine" below).
  - [ ] Images: kitty graphics protocol (fastfetch logos, image previews).
  - [ ] Emoji made of several parts as one glyph: skin tones, families (ZWJ),
        flags. Needs grapheme clustering, mode 2027.
  - [ ] Look: background opacity and blur, padding, a heavier font weight
        (JetBrains Mono ExtraBold).
- [x] **Launching Kennel again focuses the running window** instead of the
      "already running" screen (a24d60d: the doorbell asks the running one to show
      its window; the screen is only the fallback when it can't be reached).
- [ ] Try the terminal link and crash fixes where they can't be tested here. Unit
      tests cover the link checks, the `file://` paths, the cells past a shrunk grid,
      the lookups kept off the UI thread (`spots::Lookups`) and the words of a
      `file://` link's card (`spots::card_text`); nothing else was run. On the real
      screen: `ctrl+click` (`⌘-click`) on a path never hovered before opens on that
      first click; a path's underline and card come once the background lookup
      answers; a `file://` link's card shows the file's name; a lookup on a share
      that hangs is given up after five seconds (`start_lookup`'s timer has no
      test) and other paths in the tab are looked up again; a selection being
      dragged ends when another tab or a dialog takes the keys; a hidden tab resized
      and then printing doesn't crash. The `set_size` clearing and the drag ending
      on focus loss have no test, since the terminal view can't be built in one
      without gpui's test support. Decide: `ctrl+click` on text that only looks
      like a path (no such file) starts no selection and never reaches a program
      that uses the mouse, since the press is over before the disk answers. On
      Windows: `file:///C:/...` links, and links to a share (`file://server/share/...`),
      which only a click may look up, never hovering; then
      `desktop/packaging/windows/build.sh clippy`. On Linux: `scripts/check.sh`
      on Rust 1.95. Try on the real screen: Quick Look's list of a tab's
      images, now asked of the disk off the UI thread (the clicked image
      shows first, the others join it; Alt+Shift+I opens once the disk answers).
- [ ] Left open by kennel light's orange (`polish-orange-tokens`):
      - Ask the owner: a violet accent choice (#7c2fd6 on light) for anyone
        who liked kennel light's old violet. Magenta there is ANSI pink, and
        Catppuccin Latte's violet sits on other planes. It would be a new
        optional accent value, so older desktop.json files still load.
      - A token for a disabled switch's track: disabled switches (the new tab
        dialog's "Race the task", "In a new worktree") are still faint in
        light themes. The switch batch needs it.
      - Settings › Appearance › Accent on kennel light: the theme's own
        swatch (#a85400) and Yellow look nearly the same, and yellow is the
        waiting hue there. Tag the theme's swatch, or shift or drop Yellow
        when the theme's accent is already the waiting colour.
- [ ] **Two presets to check** (S, 2026-12-01). cursor.com's CLI docs now
      forward to Grok Build's and say “Cursor is now Grok Build”, so the
      `cursor` and `grok` presets may be one product. OpenCode now installs
      as `@opencode/cli`: check that the command is still `opencode` and
      that `opencode --continue` still resumes. Both came up while checking
      how each vendor writes its name.

## Roadmap

Picked on 2026-10-18 from a researched list of 97 features. Effort: S is a
day or less, M a few days, L a week or more. Built in waves, most important
first.

### Wave A, landed 2026-10-18 (e0d3285)

- [x] **Continue when the limit resets** (M): When your 5-hour limit runs out,
      Kennel types 'continue' into the stalled tabs the minute it resets.
- [x] **Send when the agent is free** (M): Write your next instruction now;
      Kennel types it in when the agent finishes.
- [x] **Start a tab with a task** (S): Type the task in the new tab dialog and
      the agent starts on it right away.
- [x] **Waiting and working timers** (S): See 'waiting 12 min' on a row and
      know which agent to unblock first.
- [x] **Inbox of what happened** (M): One list of every finish, question and
      failure across tabs since you last looked.
- [x] **While you were away** (S): Come back to '3 finished, 1 waiting 40 min,
      2 slept' instead of scanning the sidebar.
- [x] **Keep the laptop awake while agents work** (S): Your laptop won't
      suspend in the middle of an agent's long task.
- [x] **Last screen of sleeping tabs** (M): A sleeping tab shows where it
      stopped instead of a blank card.
- [x] **The last screen holds while a tab wakes** (M): Opening Kennel or
      waking a tab shows where you left off at once, dimmed a little with a
      "Starting" badge, and the live terminal fades in once it has drawn
      about as much and gone quiet, or after 2.5 s. Still needs a try with
      a real `claude --resume` on the owner's screen: whether the live
      screen is whole when it comes in, or the 0.7 s quiet wait and the
      row count need tuning. Also left: a stand-in agent that prints with
      gaps for the `wake=N` demo step, and screenshots midway with
      `KENNEL_SLOW=10`.
- [x] **Images in any session** (M): Preview images an agent reads, writes or
      you pasted, without opening a photo viewer.
- [x] **Note on a tab** (S): After a restart, a one-line note tells you what
      you were doing in each tab.
- [x] **Pin tabs** (S): Keep the tabs you use most at the top, above folders.
- [x] **Click src/foo.rs:42 to open it** (M): File paths the agent prints open
      in your editor at that line.

### Wave B, your sessions

What the direction at the top of this file asks for: everything that makes
your session history more useful. Re-picked on 2026-10-18 from waves B to D.

- [x] **Session library** (landed 2026-10-18, Alt+Shift+G): a full page of
      every session on disk, by project and by day, with its title, length,
      last message and the files it touched; open or resume one with a
      click. Builds on Alt+G and its search.
- [x] **What a session did** (landed 2026-10-18): the files it changed and
      the commands it ran, read from the transcript, shown before you resume
      it.
- [x] **Pick up where you left off** (landed 2026-10-18): on start, "yesterday
      you had 4 sessions going" with one key to wake them all.
- [ ] **Sessions running elsewhere, in the sidebar** (M, built 2026-11-15, not yet
      tried on a real screen): a Claude or Codex session written in another
      terminal or editor in the last 10 minutes, that no tab has, shows dimmed
      under "Elsewhere" at the foot of the sidebar with its folder and, when
      a Claude transcript marks it and every record read names a version
      Kennel was checked on, working or done. A click opens it on its exact
      session only when the process list (`platform::holder`) shows no Claude
      or Codex may have it, counting any in its folder whatever id its command
      line names, any Codex, a Claude in another worktree of the repository,
      and Kennel's own tabs the same way, except a Claude tab whose status
      line named another session with nothing typed into it from 10 s before
      that report on; otherwise it asks, naming the process and
      its terminal. The picker, library, welcome, "Who wrote this?",
      `why --open`, a session Kennel starts with and a closed tab put back
      (`ctrl+shift+t`, the picker, the closed tabs' undo) go through the same
      check, and the pick up offer drops sessions that aren't free, when it
      shows and again when you take it. Read with the memory meter while the
      sidebar is drawn, no timer of its own. Left before it counts as
      landed: try it on the real screen with a real
      Claude and Codex in another terminal; check the turn rules in
      `src/turn.rs` and the process matching (npm, native and Homebrew
      installs, Claude's renamed process, the terminal names) against today's
      CLIs; check which sessions Claude's `/resume` can open from another
      folder (other worktrees of the repository, an all-projects view), since
      a Claude in an unrelated folder counts as free, and whether Codex's
      `/resume` really offers every folder's; check that a Codex tab's
      session follows its `/new` and `/resume`, so Codex tabs on another
      session stop counting; check on a real Claude that its status line
      names the new session within a few seconds of a `/resume`, which the
      10 s `SETTLED` rule in `ui/elsewhere.rs` leans on (a Claude tab typed
      into since its last report still counts);
      on Windows, leave out other users' processes, whose command lines
      can't be read, so another user's or an elevated node, bun or deno
      (or a 32-bit one) doesn't make every open ask; run `scripts/check.sh`
      on Linux and the Windows build and clippy, whose `process::running()`
      and `parameter_text` were written without either at hand; waking a
      sleeping tab, and the tab Kennel starts on at launch, still start
      their session with no look at the processes (see "A look before
      waking a tab" under Next up); on the real screen, reopen a closed tab
      whose session another terminal resumed, start Kennel on a session
      while the offer of yesterday's sessions comes up, and open a session
      a tab's Claude started with `--resume` (the tab should show, or the
      toast name it); a key path to the sidebar rows. Codex rows show neither
      working nor done: a resumed Codex appends to its rollout without a new
      `session_meta` (checked in Codex's rollout recorder), so nothing names
      the version that wrote its end; tell Codex turns again once Kennel has a
      sure way to know that version. The same gap reaches the version check
      in `edits.rs` and `share.rs` for a Codex resumed after an update, which
      reads it from that first record. Later: a line in the
      usage popover for what sessions outside Kennel spent of the 5-hour
      window, which no brake can stop.
- [ ] **One history for every agent**: opencode, gemini and other CLIs that
      keep sessions on disk join the same library and search.
- [x] **Preview in the session picker** (M): See a session's first prompt and
      last few turns before you open it. Left: a look on the real screen at
      the picker's new height in a short window.
- [x] **Picker filters and sort** (M): Cut hundreds of sessions down to this
      folder, one agent or one account. Built as filter words in the picker's
      and the library's search (`agent:`, `in:`, `acct:`, `since:`, `live`,
      `cut`, `file:`), each shown as a chip, with a warning chip for a word
      Kennel can't read (src/filter.rs, ui/filters.rs). `file:` keeps the
      sessions that edited a file, from the same replay as Who wrote this?.
      Tested without a screen: parse and keeps on hand-built sessions, plain
      queries listing exactly what they did before, and `file:` on Claude and
      Codex fixture transcripts (a moved file, an unreadable session marked
      unknown). The list still sorts newest first only; no other sort is
      built. Left: a look on the real screen with
      `KENNEL_DEMO=picker,query=agent:codex_file:src/a.rs` (and
      `library,query=...`), and timing `file:` on a project with 500
      sessions.
- [x] **Search live tabs and old sessions together** (M): One query finds text
      in what your tabs printed and in every past session. Built and tested
      without a screen (term.rs on real grids, the picker's order and caps).
      Left: a look on the real screen with `KENNEL_DEMO=wait=1,picker,query=EADDRINUSE,inside`
      and a stand-in shell tab that printed `EADDRINUSE` (a custom agent running
      `sh -c 'printf "error: listen EADDRINUSE :::3000\n"; exec sh'`), then
      `enter` to check the find bar opens on the match; the time a search takes
      with 20 tabs of full scrollback; that a line pushed up by output between
      the search and `enter` still lands the find bar on a match near it. No
      test covers the gpui side, since there is no gpui test harness yet: the
      find bar opening on a match (`find.rs` `open_at`, `refind_from` from a
      point), the highlight staying on a tab's line while sessions stream in
      (`picker.rs` `set_found`), `go_to_printed`, and `Screens::kept` not
      counting as a use.
- [x] **Copy session id and transcript path** (S): Hand a session to a bug
      report or another terminal without hunting for its file.
- [x] **Fork a session into a new tab** (M): Try a second approach from the
      same point without losing the first. Claude only. Left: a try with a
      real Claude on the owner's screen: that Claude takes `--session-id`
      with `--fork-session`, that a fork quit before its first message
      forks again after a restart, that one with a message resumes under
      Kennel's id, and that its title catches up. Codex sessions are not
      forked yet.
- [ ] **Exact resume for more agents** (L): opencode, gemini and others wake
      into their own session, not just the latest one in the folder. qwen, pi
      and goose do now, by an id Kennel gives them (checked against their docs,
      not tried with the CLIs). Left: opencode (database), gemini (its store
      moved between versions), cursor (store not documented), amp (threads on
      its server), and a check of the remaining presets' docs for an id flag.
- [x] **Continue in another agent or account** (M): Move a task from Claude to
      Codex, or to your second account, without retyping the context. Built as
      "Continue in…" (`alt+shift+n`, the tab menu, the library, the limit stop's
      toast): a brief from the transcript, typed into the real CLI as its first
      prompt, so nothing is imported. Tested on fixture transcripts without a
      screen. Left: a real Codex given a Claude transcript's path (does it read
      it, and is the brief enough without it); the dialog, the brief's field and
      the toast on the real screen (`KENNEL_DEMO=hand-off=codex`); the brief
      typed in after the start on a Windows PC with npm's claude.cmd or
      codex.cmd; whether `ctrl+shift+f2` reaches Kennel on Windows (the spec's
      `ctrl+shift+o` is a recorder's key, which the key tests refuse); on the
      real screen, that a tab stopped at its limit and handed on keeps its
      "Continue at" mark unarmed through the reset with the setting on and a
      queued message; a test that the dialog disarms that tab
      (`Workspace::handed_on` from `submit_new_tab` has none, nor the
      `new_tab_exact` line or the `prompts_ready` call).
- [ ] **Links that open a session** (S): A link in your notes opens that exact
      session in Kennel.
- [x] **Earlier sessions of a tab** (S): Get back to the session a tab ran
      before you typed /clear. Built: "Earlier sessions" in a Claude tab's
      menu (resume or fork), and "Continued from" / "Continued in" links in
      the library, read from the continued-in records in the transcripts'
      tails, tested on fixtures. Left: a look on a screen (KENNEL_DEMO step
      `earlier`), and confirming on a real Claude that every version from
      1.0 to 2.1 writes the continued-in record and resumes the old session
      after it, and writes no user or assistant record into the old
      transcript on resume before you type (which would end the hold early).
      A tab held back on an earlier session is held only for the run; after
      a restart with no tab on the later session, it resumes that one.
      Opening one asks whenever the tab it came from still runs Claude in
      that folder (that Claude's `/resume` could reach it); on a real Claude,
      see whether that tab's status line can be trusted to skip the question.

### Wave C, before launch

Small things that make a new user's first day better.

- [x] **Every agent you have, found for you** (landed 2026-10-19, 30 presets): the new tab
      dialog lists every agent CLI Kennel knows that is on your PATH (Linux,
      macOS and Windows alike), with no setup and no adding presets in
      settings first (one row of four and "More agents" since 0bd24e6). Each
      row says honestly
      what waking does: "resumes the exact session" for Claude and Codex,
      "continues the latest" or "starts fresh" for the rest. More presets
      too, each command and resume flag checked against the CLI's own docs.
- [x] **Change any key in settings** (M, fe17ad9): click an action, press
      its new key; a key that is already taken says by what. Windows
      defaults that stay clear of keys other apps grab system-wide (a
      tester's Alt+G opened Gemini; graphics overlays take Alt+Z, Alt+R,
      Alt+F1). keys.json stays underneath.
- [x] **Select several tabs** (M, e96d6a1): Ctrl+click picks tabs,
      Shift+click a range; drag them into a folder together, or sleep,
      close or move them in one go.
- [x] **Bigger or smaller interface** (S, 184bb81): a setting and a key
      that scale the whole UI, not only the terminal's font.
- [x] **Proper capitalization** (S, ea47366..5048bad): sentence case in every
      menu, setting, dialog, the tray and notifications ("New tab", "Quit
      kennel"), as professional apps did then. The name "kennel" stayed
      lowercase; the copy style of 2026-12-01 replaced both rules.
- [ ] **Windows notifications don't show** (tester, 2026-10-19): a Claude
      tab finishing in the background gave no toast. Likely ConPTY from
      Windows dropping Claude's OSC 7501 reports; the fix to try is a
      sideloaded conpty.dll and OpenConsole.exe (microsoft/terminal, MIT)
      beside the exe, which portable-pty prefers. Check first whether the
      tab's dot changes on Windows. The sideload is in `kennel-w5.zip`
      (ConPTY 1.25.260930003, staged by `packaging/windows/build.sh`); waiting
      on the tester.
- [x] **Claude Code without flicker or scroll jumps** (checked 2026-10-20, 7afd8d6): Claude Code
      scrolling to the top of history while it writes, and flickering, happen in the
      terminal, which Kennel draws.
      Synchronized output (mode 2026) was already there; a view scrolled back now
      keeps its place when a redraw clears the scrollback (it went to the bottom,
      never the top). desktop/README.md says what is and isn't fixed. Left: a
      redraw that isn't synchronized can still show a part-drawn frame; check
      on the real screen with a real Claude whether its redraws are synchronized.
- [x] **Clean copy** (S, c059e21): text copied from a Claude tab without the indentation and
      trailing spaces Claude's layout adds.
- [ ] **Notifications that say which tab** (S): A notification names the tab,
      folder and how long it has waited, not just 'waiting for input'.
- [x] **Waiting on what** (S, landed 2026-11-15): a Claude tab waiting on you
      says what for on its row, in the inbox and in the notification ("Run git
      push --force", "Asks: Postgres or SQLite?"), from the transcript's one
      open tool call (`src/turn.rs`); anything unclear keeps "waiting on you".
      Tested against hand-written transcripts only. Left: a real Claude run
      to see whether Claude writes the call to its transcript before it shows
      the question, and how often it is there by the time it asks (one read,
      then one more 300 ms later); the row, inbox and notification looked at
      on a real screen, in light and dark themes and a narrow sidebar; and
      Codex once its rollouts are checked for how an approval is logged.
- [x] **Turns cut off by a crash, a quit or a reboot** (S, landed 2026-11-15):
      `mid-turn.json` notes the Claude sessions working or waiting on you
      (and which), is left as it is on quit, the next start reads each
      transcript's end and marks the turns it shows unfinished ("asking to
      run" for one that was waiting, never "running"), and one toast that
      stays until taken or closed (no timer or newer toast sends it away)
      wakes them and types continue once each is free, never into a tab that
      comes back waiting on you, one you have typed into since Kennel
      started, one its brake holds, or one with a brake Kennel has no recent
      share to check against. Tested with
      transcripts cut after every record, and the note, the quit, the toast
      stack and the continue steps without a window. Left, all with a real
      Claude: whether
      Claude writes `[Request interrupted…]` when Kennel stops it on quit (if
      so, a quit reads as finished and is never offered), whether it sends a
      status report within 1.5 s of drawing once resumed (else Kennel types
      continue without enter), what
      continue does after a turn that was waiting on a permission, a real
      crash and a real power cut, a startup menu that could catch the typed
      word; the row and the toast on a real screen; Linux and Windows; and
      Codex. Also left: a tab with a brake is almost never continued right
      after a start, since shares are read only for running tabs; reading
      the shares of the cut-off tabs before deciding would let those with
      room left go on.
- [x] **Usage always in view, with alerts** (landed 2026-10-20): a quiet
      meter at the foot of the sidebar for the open tab's account ("5h 42%",
      "Week 91%", thin bars, reset time on hover), porchlight at 80%, flare
      at 95%, one notification at 80% per window; a click opens the full
      popover. "Plan usage" in the tray menu and the key sheet. Left: the
      80% notification is sent again after a restart within the same
      window (which windows had theirs is kept in memory only), and the
      meter's tooltip is untried on a real screen.
- [x] **A new tab dialog that holds 20 agents** (S, 0bd24e6, `alt+m` opens the list):
      the run choice is a grid of tall tiles, 4 a row, with no scroll or cap,
      so 20 found CLIs make 6 rows and push the dialog off a laptop screen.
      One row of 4 tiles (Claude, Codex, shell, your last used agent), then
      "More agents (N)": a list you type to filter, with each agent's mark
      and wake note, arrows and enter. The dialog stays the same height
      whatever is installed; number keys stay on the top row. Test with 30
      fake CLIs on PATH.
- [ ] **Context nearly full** (S): A tab whose context is almost full gets a
      badge, so you can /compact on your terms.
- [ ] **Status from bells and notification escapes** (M): built
      (`src/signs.rs`): agent tabs whose program reports nothing get waiting
      from a bell or a notification, working from a spinner's frames, and
      finished; shell tabs get waiting from a notification. Tested with unit
      tests and a stand-in agent in a real pty. Left: try every agent preset
      on a real screen and tune the 0.3 / 0.4 / 2 / 5 / 5 s times to what
      each draws; check the tooltips, the composer's line and the toasts on
      a screen; an animation that starts right as a turn ends, with no
      pause, still reads as working until it stops; a question asked
      without a bell (an allow or deny menu) reads as finished, so a
      notification says finished while it waits on you (a queued message
      is kept out of it: it becomes a draft); try a real Claude started by
      hand in a shell tab with its notifications sent as OSC 9, which
      should leave the shell tab waiting on you and awake until you type;
      answering OSC 99 `p=?` queries; nothing drives `TerminalView` or the
      workspace in a test (the quiet timer, a click counting as an answer,
      and `on_terminal` calling `Queue::heard` and `undo::turn_copy`; those
      two decisions are tested on their own).
- [ ] **No 'done' during a background build** (S): No false 'finished' while
      the agent's background test run is still going.
- [ ] **Background agent count** (S): See '+2 agents' when Claude runs
      background agents in a tab.
- [ ] **Filter the sidebar by status or agent** (S): Show only the tabs
      waiting on you, or only Codex tabs.
- [x] **Keyboard pass** (M): every button, switch, segment, stepper and
      checkbox is a tab stop with a ring from Tokens (`controls::keyable`);
      tab stays inside a dialog or popover (`ui/keyboard.rs`); `ctrl+f6` /
      `cmd+f6` takes the keys to the window's buttons; esc on a control
      leaves it; focus goes back where it was when an overlay closes, and to
      the overlay or the tab when what had it goes away. A confirm keeps its
      own keys: its answers are no tab stops and the controls key does
      nothing there, so only the answer it marks takes enter. Settings tabs
      down the page, the theme cards and key list as stops in place.
      theme.rs tests the ring at 3:1 on every surface of every theme and
      accent; actions.rs tests, against Kennel's default keys and the fixed
      ones on every system, which key runs what on a control. No test drives
      focus in a window, so `tab_within` (tab kept inside a dialog),
      `give_keys_back` (the keys back on the same tab only) and `keys_lost`
      (the keys recovered from a toast that went) are untested. Not yet
      tried on a screen with a keyboard only, on any system: check those
      three, the ring around each control, that every toast and getting
      started button is reached, that tab in a confirm only moves its own
      mark, and that `ctrl+f6` isn't taken by the desktop (or `cmd+f6` on a
      Mac, which may need `fn` on a laptop).
- [ ] **One highlight in the picker and library** (S): after `shift+tab`
      to a button there, the list's selected row stays lit while enter
      presses the button. The row could dim while a control has the keys.
- [ ] **Screen readers** (M): the gpui in use (gpui-pre 0.3.9) has
      AccessKit: elements take a role, a name, toggled and expanded states,
      and the macOS, Wayland and X11 backends start an adapter when a
      screen reader asks (`a11y_init`; Windows not checked, its crate isn't
      built here). The keyboard pass gave every control a role and a name.
      Still to do: try VoiceOver, Orca and Narrator; give lists (the
      sidebar's tabs, the palettes, the menu) list roles and
      `aria_active_descendant` on the selected row, so a reader follows the
      arrow keys; say what a tab's status is. The terminal is done in code
      (`terminal/a11y.rs`: `Role::Terminal` named "proj, Claude", a text
      run per row on screen with the caret at the cursor, read at most
      every 300 ms and only after a change, and uncached in pane.rs while a
      reader is connected, since gpui drops a cached view's nodes from a
      frame that reuses it), and so is a question's body (`aria_description`
      and a label node) and a dialog's line under its title. Left: the hand
      pass in TESTING.md's "Screen readers"; whether VoiceOver speaks new
      output by itself or only when asked (if only when asked, announce new
      lines through a polite live region); whether a question's body is read
      twice (as the alert's description and as its label node), and if so
      keep one; and the caret for agents that hide the cursor and draw their
      own, like Claude, which gets none now. No test sees the terminal's
      node in a real frame: gpui's test window drops `a11y_init`, so a11y is
      never active there, and the tests stop at what `a11y::push` hands
      gpui.
- [ ] **Resize the sidebar from the keyboard** (S): the divider takes only
      a drag now.

### Later

Kept from the researched list; each needs a reason that fits the direction
before it is built.

- [ ] **Cost and time per session** (M): See which agent is burning through
      your plan.
- [x] **Usage over days** (M): See which project and session ate your week:
      the library's "Usage" view and `kennel-desktop usage`, each project's
      share of its account's token weight in the transcripts on the machine
      over the last 7, 14 or 30 days, a bar per day, and the sessions that
      used most. Each account is its own whole, never added to another.
      Tested on fixtures (two Claude accounts and a Codex one, a fork, a
      message on several lines, a transcript Kennel can't read, day edges
      in other time zones and across a change of clocks), equal to the
      brake's weights, and by a golden `--json` run. Left: a look at the
      view on the real screen in a dark and a light theme, with one account
      and with two (`KENNEL_DEMO=library,library-usage`, and
      `usage,usage-history` for the popover's link, whose negative margins
      want checking), 30 bars beside a long project name at the library's
      width, Linux and Windows builds, and comparing its 7-day shares with
      a real account's weekly percentage over a week, to say how far they
      can be trusted.
- [ ] **A minimum contrast for the terminal** (M): an option in Settings ›
      Terminal that lifts any cell color under 4.5:1 against the terminal's
      background, as some terminals offer. The sixteen ANSI colors are each
      theme's own upstream palette and are left as they are: one-light's
      yellow is 1.88:1, and in light themes white (7) and bright white (15)
      are 1.00:1, white on white. The cursor is already held to 3:1
      (`theme.rs`, `every_theme_meets_the_contrast_rules`).
- [ ] **Time the usage view's read** (S): every opening of the view, every
      change of its days and every `kennel-desktop usage` reads all the
      transcripts of the window again, off the UI thread. The brake's first
      weekly read took 5 to 6 s for 3.4 GB, so 30 days of a big account
      could take tens of seconds of CPU. Measure it on a real account (read
      only), say it in the README, and keep what was read between openings
      if it is slow.
- [ ] **Presets for Claude and Codex** (M): Make 'Claude opus, high effort' a
      tab type that still resumes by exact id.
- [ ] **Worktree setup** (M): A new worktree gets its .env and dependencies,
      so the agent's first build works.
- [x] **Reminder after a long wait** (S): Get a second nudge when a question
      has waited too long. Built with snooze below; the screen check is in the
      launch checklist.
- [ ] **Toasts for background tabs** (S): Notice a tab that needs you even
      while Kennel itself is in front.
- [ ] **Mute per folder or tab, quiet hours** (M): Silence one noisy folder
      without turning every notification off.
- [x] **Snooze a tab** (M): Hide a tab from Alt+U and notifications until a
      time you pick. Built: 30 min, 1 hour or until opened, in memory only.
- [x] **Watch a tab for some text** (M): "Notify me when it prints…" from the
      tab menu or Alt+Shift+O: plain text, case ignored, `*` for anything on
      the line, read from new output only (src/watch.rs, ui/watch.rs). One
      notification or toast and an inbox line, then the watch ends, or keeps
      on at most every 10 s. An eye on the row while watched. In memory only.
      The screen check is in the launch checklist.
      Still open: a time of your own choosing.
- [ ] **Mark unread, with a reason** (S): Flag a tab to come back to, and tell
      'waiting on CI' apart from 'stalled'.
- [x] **Copy the last answer** (M): Copy the agent's latest reply as the
      model wrote it, Markdown and code fences intact, from any Claude or
      Codex tab, awake or asleep, and from the picker and the library.
      Read from the transcript (facts::last_answer), tested on fixtures:
      an answer split around tool calls, a turn still going, Codex's
      agent_message, a tail cut in the middle of a record, a 4 MB
      transcript, and the text byte for byte. Still left: a try on a real
      screen (the menu line greyed out with its reason, the fourth button
      beside "Copy id" in the picker, the toast) and against a real
      Claude and Codex session, on Linux, macOS and Windows, including
      whether Codex writes an image-only prompt as an empty user_message
      with `images` or `local_images`, and Claude as a user record with
      only an image block, as the fixtures guess (a prompt that is only
      another kind of attachment, such as a PDF, starts no turn of its
      own, so its answer is joined to the turn before's); that a tab
      waiting for your approval reports itself blocked only mid-turn, as
      the copy assumes when it gives the turn before's answer, and that
      the program's own turn reports idle while a background agent works
      on; whether
      `shift+cmd+y` reaches Kennel on a Mac with the Stickies service on,
      and `ctrl+shift+insert` on Windows.
- [x] **Show which account each tab runs on** (S): Once a folder sets
      `CLAUDE_CONFIG_DIR` or `CODEX_HOME`, the row and pane header name the
      tab's account, and the new tab dialog names the one a new tab will
      use. Named for the folder or by "Account name" in the folder
      environment dialog (`folders::account_label`). Unit tests for the
      names and old `tabs.json` files, on a Mac. Left: a look at the row,
      header and dialog on the real screen, dark and light, on every system.
- [x] **Pick the account per tab** (M): folded into "Accounts by name"
      under Done (`chosen_account`, docs/design/accounts-ux.md).
- [ ] **Branch a worktree from any ref** (S): Start a worktree from
      origin/main or any branch, not only what the folder has checked out.
- [ ] **Worktree cleanup view** (M): See every worktree with its size, state
      and age, and remove the ones you tick.
- [x] **Open in your editor** (S): The tab's folder in your editor from the
      tab menu, the pane header and `alt+shift+d`; Mac editor apps found in
      their bundles; editors to pick in settings; "Show in Finder" for a path.
      Left: trying it on a Mac with each editor app (unit tests only so far),
      and Windows' `explorer /select,` and code.cmd on a Windows PC.
- [x] **Select several tabs** (M, e96d6a1): Sleep, close, move or mark read many tabs
      at once.
- [ ] **Undo sidebar actions** (M): Take back a wrong drag, a folder delete or
      a bulk sleep.
- [ ] **Folder emoji, color and defaults** (S): Tell your work account folder
      from your personal one at a glance.
- [ ] **Tab templates** (M): Open your usual set of tabs (Claude, Codex, a dev
      server) for a project in one step. Built as project sets, saved from
      the tabs you have (`src/sets.rs`, `desktop/src/ui/sets.rs`, the
      folder menu, the new tab dialog's "Sets", Settings › Tabs): sets.json
      loading, quarantine, unknown fields, refused paths and a worktree made
      with real git have unit tests, and opening a set in a throwaway state
      folder (folder, env, agents, notes, brakes, no sessions, the shell
      line typed with no enter) has app tests, all on a Mac. Left: the
      `KENNEL_DEMO` steps `save-set=NAME` and `open-set=NAME` screenshotted
      with stand-in agents; a look on the real screen (the "Sets" heading,
      the picked set in the dialog, the name dialog, the settings rows, a
      task reaching Claude as its first prompt and a shell's line waiting
      unentered); Windows paths (`\` in a saved folder, drive letters) on a
      Windows PC; and a way to write a tab's task in the app instead of in
      sets.json.
- [ ] **Start command for shell tabs** (M): A shell tab running your dev
      server offers to start it again after a restart.
- [ ] **Keyboard hints** (M): Grab a path, hash or URL from the screen without
      the mouse. Built (`src/hints.rs`, `desktop/src/terminal/hints.rs`, key
      `hints`): finding targets and labels have table tests, and the key
      handling and the labels closing once output, scrolling or a resize
      moves the text under them have unit tests, all on a Mac.
      Left: the `KENNEL_DEMO` steps `hints` and `hints-pick=as` screenshotted
      in headless weston with a stand-in agent printing paths, URLs, hashes
      and ids; a try on a real screen (labels line up with their cells at
      every font size, the fade, `calm` making it instant, a path opening in
      the editor, `w` reaching "Who wrote this?", a session id switching
      tabs, the labels going at once when output scrolls an idle tab, typing
      labels with an input method active); whether Claude, Codex and zsh
      (run-help) use `alt+h`; `scripts/check.sh` on Linux; on Windows, whether
      `ctrl+shift+;` reaches Kennel as written or as `ctrl+:` (both are
      bound), since every free `ctrl+shift` letter is taken (the spec asked
      for `ctrl+shift+e`, which the recorders take).
- [ ] **Kitty keyboard protocol** (M): Programs can tell Ctrl+Enter, Ctrl+I
      and tab, and other key combos apart.
- [ ] **Import your Ghostty look** (M): Bring your Ghostty theme, font and
      cursor over in one click.
- [ ] **Leader key** (M): Give Alt+U and Alt+E back to your shell.
- [ ] **One-line rows** (S): Fit twice as many tabs in the sidebar.
- [ ] **'New output below' pill** (S): While you read back, a small pill tells
      you the agent kept going.

### Not decided yet

- Send a prompt to several tabs: Run /compact on every idle agent, or git pull
  in every worktree, safely.
- Jump between turns and prompts: Jump back to where the agent's last turn
  began, or to the previous shell prompt.
- Open scrollback in your editor: Search or save a tab's whole output with
  less or your editor.
- Follow the shell's cd: A shell tab's path and branch update when you cd
  somewhere else.
- Show where a link goes: See the real URL behind a link before you click it.
- Images and multi-part emoji: fastfetch logos and image previews show as
  images, and flags or skin tones as one emoji.
- Escape sequence inspector: A debug panel that shows why a tab's status is
  stuck.
- Minimum contrast: Claude's dim gray and diff colors stay readable on every
  theme.
- Follow the system's dark or light mode: Kennel and the agents inside it
  switch with your desktop.
- Crisp text and window: Text looks as crisp as in the best native terminals, including
  Claude's boxes and spinners, with an optional see-through window.
- Agents survive a Kennel crash or upgrade: Updating or crashing Kennel no
  longer kills agents in the middle of their work. Design and a spike behind
  the `holder` feature: docs/design/survive.md, which lists what is left (L).
- Processes of a tab: See what a tab is running and stop one runaway process
  without killing the agent.
- kennel-desktop status and next: Show '2 waiting' in waybar, or jump to the
  waiting tab from a compositor key.
- Send to a tab from scripts: Scripts can type into a tab or read its screen.
- Run a command on news: Get a phone push with ntfy when an agent waits, using
  your own command.
- Scheduled prompts: Start an agent with a prompt at a set time.
- Agents that drive other tabs: A lead agent starts workers in other tabs and
  waits for them.
- AI tab names and folders (asked 2026-11-28): with an API key you add,
  Kennel names a new tab from its first prompt instead of you typing it. It
  then compares that topic with the tabs already running: a match goes into
  that tab's folder, and anything else gets a new folder. A preference picks
  how the sidebar sorts, by topic or by folder as today. Open questions:
  - "Nothing leaves the machine": this would be Kennel's first network
    connection that isn't the update check. So it is off until you add a
    key, says what it sends (the first prompt, or only the tab titles) and
    where, goes in PRIVACY.md, and may be better as a plugin (a separate
    program).
  - A key typed into Kennel has to be stored safely, in the system keychain,
    never in desktop.json.
  - Could a local model or the agent's own CLI do the naming instead, so
    nothing leaves the machine?
  - A tab you named by hand, or a folder you made yourself, is never
    renamed or moved.
- Phone companion: Check and answer agents from your phone.
- Tabs on another machine: A folder whose tabs run on a server and resume by
  session id.
- Browser use: An agent can open, see and click the web app it is building.
  Ways in, smallest first: show a tab's dev server URL on its row and open
  it in your browser; start a tab with a browser MCP server (Chrome
  DevTools or Playwright) passed on the command line (`claude --mcp-config`,
  `codex -c mcp_servers...`), so nothing is written to `~/.claude` or
  `~/.codex`; or a browser pane inside Kennel, the costliest, since GPUI has
  no web view.

### Decided against for now

- **Resuming the same session on another account** (2026-11-19). When a
  tab hits its limit, "Continue in…" starts a new session on the other
  account from a written brief and the old transcript's path; Kennel
  doesn't copy the transcript into the other account's folder to resume
  it there, since Kennel never writes transcripts and Claude may drop or
  warn about the first account's thinking anyway (not checked on a real
  Claude). Asked for by people with several Claude subscriptions; revisit
  only if the brief proves too thin.

- Status labels: Mark tabs as todo, in progress, in review or done, and
  group by that. A task board is not what Kennel is.
- Done shelf: Move finished work out of the way without closing it. Sleep
  and pins cover it.
- One task, several agents: Send the same task to Claude and Codex, or two
  models, in separate worktrees and compare. That is an orchestrator.
- Command palette: Find any action by typing, with its key shown next to
  it. The key sheet (alt+/) already finds and runs any action.
- Comment on diff lines: Leave comments on lines of the diff and send them to
  the agent as one prompt.
- Export a session to Markdown: Save a readable you-and-agent transcript to
  share with a teammate.
- Shell command finished: A shell tab tells you when a long build or test run
  ends.
- PR and CI state on rows: See a branch's PR number and whether its checks
  passed.
- Push and open a PR: Open a pull request for a worktree's branch from the tab
  menu.
- Transcript age and disk use: Know that Claude is about to clean up an old
  session before it is gone, and see what takes disk space.
- Review a tab's changes: See what the agent changed without leaving Kennel.
- Warn when two agents share a checkout: Know when two awake agents are
  editing the same working tree.

## Terminal engine

Today: alacritty_terminal keeps the grid, Kennel draws it with GPUI. Every
nicety native terminals have (images, grapheme clusters, font shaping details) is ours to
build. Options, none started:

- Keep alacritty_terminal and add the missing pieces one by one.
- libghostty-vt: Ghostty's terminal state as a library. Better correctness
  (graphemes, kitty protocols), still Kennel's renderer. Zig toolchain, young
  C API.
- Run inside real Ghostty, as a terminal program: perfect rendering for free,
  but it would be a terminal UI again, which Kennel archived for this app.

## After launch

Work for after the first release. Each still has to earn its place against
"What Kennel is not" before it is built.

- Small releases with clear notes, often.
- A short "Kennel in 60 seconds" video on the site and the README, and one short demo per
  headline feature.

**Things other people can build on**
- Editor extensions: `kennel-desktop lsp` (built, see Done) covers any editor with a
  language client. Left: trying the README's Neovim and Helix setups in the editors
  themselves, and a small Zed extension and VS Code extension that start it, in separate
  repos, only if people ask for one.
- A read-only command line others can call: `kennel-desktop tabs --json` (names, status,
  waiting time), `kennel-desktop waiting`, `kennel-desktop open <session>`. For Raycast,
  Stream Deck, status bars (waybar, desktop shells), shell prompts showing "2 waiting".
- The write side: `kennel-desktop open DIR --task "..." --agent NAME --folder NAME` is
  built (see Done). Left: model and effort for Claude and Codex on the command line,
  `send TAB text`, `focus --waiting` and `toggle`; `send` waits for the doorbell to say
  which caller may do what (read tabs, open tabs, type into one).
- Later, a local events stream (a tab started waiting, finished, slept) on the doorbell
  socket, read-only first.
- An agent guide (`getkennel.dev/agent-guide.md`) and a skill, so a coding agent can set
  Kennel up and use `why` for you.

**Plugins and a marketplace** (welcomed, decided 2026-10-20), in three steps so Kennel
stays fast and safe:
1. A gallery of things that are data, not code: themes, agent presets (command, resume
   flag, how its status shows), key maps, folder setups (the environment for a second
   account). Small files, installed with one click, reviewed in a community repo, shown on
   the site.
2. Plugins as their own programs, talking to Kennel over a local API (the doorbell socket,
   or a new one): read tabs and their status, get events (started waiting, finished,
   slept), open a tab or a session, add a command to the command list, show a small badge
   or a line on a tab. Each plugin declares what it needs (read tabs, open tabs, see
   output) and Kennel asks once before granting it. A plugin that crashes or hangs can't
   take Kennel down; Kennel never loads code into its own process. The `why`, `tabs` and
   `waiting` commands above are the first pieces of this API.
3. A marketplace on getkennel.dev and inside settings: browse, install, update and remove
   plugins and gallery items, each with its source repo, its permissions and who made it.
   Reviewed before listing; a plugin that misbehaves is pulled.
- Later, if people ask for it: panels drawn inside Kennel by a plugin, sandboxed (for
  example WebAssembly), only after steps 1 to 3 have real users.

**Docs**
- Docs on getkennel.dev/docs: install per system, every key, each feature, agent presets,
  troubleshooting, versioned per release.
- README in more languages, with a check that the translations stay in step.
- A benchmarks page: memory, startup and idle CPU, measured with `scripts/bench.sh`, with
  the method.
- A wall of setups: people's themes and sidebars, sent in as screenshots.

**Community and the project itself**
- GitHub Sponsors and a SPONSORS.md; the sponsors on the site.
- Good-first-issue labels, a MAINTAINERS file, clear review rules for outside PRs, and
  release notes thanking each contributor.
- Discussions for ideas and questions (templates exist).
- No telemetry, ever; downloads from GitHub Releases are the only count.

## Ideas

- Folders: a default start folder per folder, colors or emoji per folder.
- Agents by exact session id, like Claude and Codex: opencode
  (`opencode --session <id>`), gemini (`gemini --resume <uuid>`). Both make
  their own ids, so Kennel would have to read them from their stores (see
  "Exact resume for more agents"). Today they resume with their own
  "continue latest" flag.
- Later, paid users.

## What Kennel is not

Kept from the original PRD, so new ideas stay small:

- Not a custom Claude or Codex UI: no chat view, no message rendering. It runs
  the real CLI and passes bytes through.
- Not an importer: it never copies or writes transcripts. It reads them to
  show titles and, while the picker is open, to search inside them, in
  memory only.
- Not a terminal multiplexer: simple splits (up to four panes, in one fixed
  level of up to three columns), but no nesting, no layout language, no
  config file for panes and no remote attach. A pane only shows a tab the
  sidebar already has. Plugins are welcome as their own programs over a
  local API, never as code loaded into Kennel (see "Plugins and a
  marketplace").
- Closing a tab never deletes anything; transcripts belong to Claude and Codex.

## Done

- [x] **A Windows test that lost the race with Git Bash starting** (S,
      2026-12-01, `fix-flaky-statusline-test`).
      `statusline::tests::a_stopped_command_takes_what_it_started_along`
      gave the command 300 ms, and a slow Windows runner took longer just to
      start Git Bash, so it was stopped after opening `started` but before
      writing the pid in it. The test now tries 300 ms, 1 s, 3 s and 10 s
      until the command has written the pid, and still checks that pid is
      gone after the stop.

- [x] **Daily fixes from the 2026-11-30 audit** (S, `daily-fixes`), each
      with a unit test, not yet tried on a real screen:
      - Sleeping a Codex tab by hand before it learned its session leaves it
        running with a toast (`loses_session` in `ui/tabs.rs`), as the timer,
        low memory and the brake already did.
      - A Claude tab whose status line named another session, with nothing
        typed into it from 10 s before that report on, no longer counts as a
        holder (`OwnTabs::settled`, `platform::holder`). Codex tabs still
        count: Kennel has no fresh word of which session a Codex tab is on.
      - A session no Claude or Codex may have open opens without a question,
        however lately it was written (`step` in `ui/elsewhere.rs`); the
        "active in the last 2 minutes" question is gone. Only a Claude or
        Codex Kennel can't see at all (in a container or a VM, or on another
        machine writing a shared folder) was caught by it, and only while it
        was writing.
      - A sleeping tab whose folder went says "Folder missing" on its card,
        with the note a failed wake gives (`folder_gone` in `ui/cards.rs`),
        read off the UI thread when the card first draws and again on a
        switch to the tab or a wake. Its sidebar row still looks like any
        sleeping tab's.
      - "More agents" in the new tab dialog shows no count at zero
        (`more_count` in `ui/new_tab.rs`); the dimmed row stays so the
        dialog keeps its height.
- [x] **Kennel's own sounds** (S, 2026-11-30, `signature-sounds`). Two
      marimba sounds from `scripts/sounds.py` (pure Python, byte-identical
      on the same machine), 24 kHz mono 16-bit, in
      `desktop/assets/sounds` and carried in the binary (`Chime::wav`).
      macOS plays them with NSSound `initWithData:`, Windows with
      `PlaySoundW` from memory, Linux from a copy in the state folder's
      `sounds/` through the first of pw-play, paplay, aplay and
      canberra-gtk-play that plays it, with a 3 second limit on each and
      a notification or event media role; each falls back to the system's
      own sound. "Done" and "Needs you" beside the switch play them
      (`alert::play`, no do-not-disturb check). Played through Kennel's
      code on this Mac by a throwaway test; not yet heard inside the app,
      or at all on Linux and Windows.
- [x] **Toasts as a stack** (M, 2026-11-22, `feature-toasts`). Toasts pile
      up with the newest in front and up to `PEEKS_TOAST` older ones peeking
      above it, narrower and dimmer (`ui/toasts.rs` `stack`, `shade`); the
      pointer over the stack, a swipe or the keys on a toast fan it out
      into a column, on springs, cut under reduced motion. A toast swiped
      toward the edge past `SWIPE_TOAST` or flicked faster than
      `FLICK_TOAST` slides out (`follow`, `throws`, `Swipe`); short of that
      it springs back, and the click that ends a swipe is eaten. `MOST` is
      3. Unit tests cover the folded and fanned places, the shade, the
      front toast, the swipe's slop, resistance, threshold and flick, and a
      headless stack that fans out and loses its front one to a swipe;
      KENNEL_DEMO has `toast-stack`, `toast-fan` and `toast-swipe=PX`. Not
      yet seen on a real screen (see the screenshot list above).
- [x] **A calmer, more visual settings page** (M, 2026-11-22,
      `feature-visual`). Every setting row leads with an icon in a tile and
      says what it does in one short line; the rest is behind an info mark's
      tooltip (the README keeps the long explanations). Section headings
      carry their nav icon in the accent's soft tile, the cursor choices draw
      each shape, and the second line switch shows a tab row with and
      without it. Agents and accounts use the same tiles, sets and saved
      prompts start under their setting's label. Empty states ring their
      well, and the timeline with undo off has a "Turn on undo" button. Seven
      icons that never loaded (snooze, reset terminal, workspaces, saved
      prompts, the key sheet's, the timeline's branch) are carried now, and a
      test checks every icon path in the source loads. Not looked at on a
      screen yet. The info mark's tooltip is hover only, so the keyboard doesn't
      reach it.

- [x] **Tests that fail under heavy load** (S, 2026-11-21,
      `fix-load-flaky-tests`). `state::tests::lock_is_exclusive` and
      `looking_at_the_lock_never_keeps_a_starting_kennel_out` expected a lock
      let go to be free at once, but a child another test forks holds a copy
      of every open file until it execs; they now wait for the lock to come
      free (30 s bound for a failing test). The second also took a 15 ms
      sleep against `lock_at_start`'s 50 ms of retries: the retry loop is
      `lock_retrying` now, and the test lets the probe go from inside its
      first wait, so it really retries whatever the load. In
      `terminal::child_size::tests` the stand-in agent is a `Hears` that
      waits for each size it is told to be written down, so no SIGWINCH
      merges with the next one and no read comes before the last lands: the
      storm test now asks for all sixty sizes in order (was "more than 13"),
      the drag test that every size told was heard, and the shown-again
      test no longer leans on a 300 ms sleep. Also widened: the
      `statusline` and `usage` tests that gave a killed process 2 s to go
      (now 30 s) or bounded a call by 2 or 3 s next to a 3 s sleep (now the
      call's own deadline, with `sleep 30` so the output alone proves it
      didn't wait). 30 runs of all of them under 12 CPU burners and a
      release build (load average to 46): no failures.

- [x] **Reset terminal** (S, 2026-11-19, `feature-reset-terminal`). The
      `reset-terminal` key (`ctrl+shift+r`, `alt+cmd+r` on a Mac as in
      Terminal, none on Windows where Ctrl+Shift+R is a recorder's), "Reset
      terminal" in a running tab's menu and Edit › "Reset terminal" on a Mac
      call `Screen::reset_modes` (`src/term.rs`): it draws a synchronized
      update the program never ended, then feeds alacritty the escapes for
      the main screen, no mouse reports or encodings, no focus reports or
      bracketed paste, plain cursor keys and keypad, the cursor shown in
      its configured shape, wrap on, insert off, alternate scroll on, US
      ASCII in G0 to G3 with G0 in use, SGR 0, no hyperlink, and OSC 104,
      110, 111 and 112, with the scroll region and origin mode reset inside
      DECSC/DECRC so the cursor stays put. Nothing goes to the program and
      the scrollback stays (`alacritty`'s own RIS would wipe it). A toast
      says it was done, since a terminal that wasn't stuck shows no change.
      Tested on the term state: every mode a crashed TUI leaves, the
      scrollback and main screen kept with the cursor where the shell left
      it, letters instead of line-drawing glyphs and the whole screen
      scrolling again, an unended sync update drawn and a half-sent OSC
      ended, and the theme's colors back. Left: try it on a real screen
      with a TUI killed by `kill -9` (htop, vim) on each system, and the
      menu bar item and `option+cmd+r` on a Mac. Not done: the tty's own
      modes (echo off, raw), which live on the program's side of the pty
      and need `stty sane`; Kennel could set the pty's termios from its
      side later.

- [x] **Saved prompts** (S), on `feature-saved-prompts` (2026-11-19).
      Kept in desktop.json (`prompts`, read leniently: an entry Kennel
      can't read costs only itself and is written back as it was).
      `saved-prompts` (Alt+Shift+T, ⇧⌘P, Ctrl+Shift+F5 on Windows,
      since Ctrl+Shift+F4 is switch-account's) opens them under the pane's
      more button; "Type a saved prompt" is a submenu of a running tab's
      menu. Enter or a click types one, 1 to 9 pick by
      place. Typed with `type_text` (a paste, bracketed when asked for, no
      enter) or, for one saved with "Press enter after it",
      `send_message`. Refused with a toast on a tab asleep, starting or
      blocked on a question. Settings › Agents adds, edits and deletes
      them (ui/prompts.rs); tested headless, with the menu's lines and
      digits and desktop.json's reading in unit tests. Still needs a real
      screen: the list hanging from the more button and its digits, the
      submenu, the settings rows and dialog, and a prompt typed into a
      real Claude, Codex and shell tab on Linux, macOS and Windows
      (bracketed paste lands as one message, enter goes only when set).
      Not done: moving a prompt up or down the list.

- [x] **Name shell tabs by what runs** (2026-11-19, `feature-shell-names`):
      a shell tab with no name of its own shows the command that has its
      terminal (`Tab::running`, after your name and a session's title,
      before the folder's), back to the folder's name at the prompt.
      `platform::process::foreground`: the terminal's foreground group
      (tpgid) and its leader's command line from `/proc` on Linux, `e_tpgid`
      and `KERN_PROCARGS2` on macOS, the newest program the shell started in
      the tab's job and its PEB on Windows, as plain rules in tree.rs
      (`foreground`, `windows_foreground`) with table tests. The naming
      rules (terminal/running.rs: file names, scripts by their own name,
      whole paths cut, 40 characters at a word) have table tests, and
      `a_shell_tab_names_the_command_that_has_its_terminal` runs `sleep 30`
      in a real `sh -i` on a pty and sees it come and go (passed on a Mac).
      Read only after output, 150 ms later and at most once a second.
      An unchanged rename field no longer saves the command it showed.
      Left: a try on a real screen (the row's name changing as commands
      start and end, nvim, a pipeline, `ctrl+z`, ssh); `scripts/check.sh`
      on Linux, where the live test also runs; on a Windows PC, PowerShell,
      cmd and Git Bash tabs, `npm run dev` there (cmd running node), and
      whether reading the PEB once a second under a chatty dev server costs
      anything.
- [x] **The UX audit's speed findings** (2026-11-19, `ux-speed`), all 12.
      tabs.json goes through a writer thread shared with desktop.json
      (`writes.rs`: newest text per file, `writes::now` for the quit path
      and tests, `flush` on quit, a failed write still toasts). Where a
      Claude transcript was found is kept and asked first (one stat; gone
      from there, walked for again). Reopening a Codex tab asks only the
      day folders (`Rollouts::has`) and leaves a walk to the wake. Off the
      UI thread: the race view's lane transcripts, tab completion in the
      new tab dialog (and `complete_dir` filters by name before a stat), the
      editor setting's PATH search (once per opening, `open_file::found`).
      Drawn only in sight: the race diff (`uniform_list`, read into lines
      once), the timeline's moments, the sidebar's rows (the active tab, a
      rename, a drag and the drop folder always). Asked once, not per frame:
      the tab menu's folder and the library's changed files. A waiting
      label redraws when it would read differently (`next_label_change`),
      working tabs still each minute for `sync_awake`. "Commit by session"
      lists 8 files a commit and "N more files". Still to look at on a
      screen: the race diff's sideways scroll and scrollbar, the timeline's
      padding and rail, and the sidebar while scrolling fast.

- [x] **Edge states, from the UX review** (2026-11-19, `ux-states`). The
      welcome looks for Claude and Codex again when the window comes back
      or the agents change (`Welcome::recheck`), and offers "Open a
      session" only where it leads somewhere (`cards::offers_open`); a
      program silent at start stops showing as starting after
      STARTING_GRACE (3 s, 10 s for Claude and Codex) without counting as
      started (`Run::quiet`); the sidebar's spinner counts only rows in
      sight (`sidebar::overlaps`, `spins_in_sidebar`), with ux-speed's
      culling building the rows; the sidebar docks only
      while the pane keeps MIN_PANE (`workspace::docks`); empty states quote
      at most 32 columns of the query (`controls::quoted`); workspace,
      account and branch widths count columns (`text::columns`); session
      titles and pasted names drop escapes, controls and hidden characters
      (`text::shown_title`); a missing Git or the Mac's stand-in says what
      to do (`git::not_started`, `platform::git_missing`); a cut folder name
      has a tooltip. Not yet looked at on a real screen; the
      sidebar's culling isn't measured with scripts/bench.sh yet, and the
      new tab dialog still offers a worktree when no git is on PATH.

- [x] **A release build without warnings** (2026-11-19). `focus_place`,
      `demo_earlier` and `undo::Ticket::detached`, which only the
      KENNEL_DEMO steps and tests call, are compiled only in debug and test
      builds, so `cargo check --profile desktop` warns about nothing.
      `side_by_side` is in every build again, since a race shows its lanes
      side by side.
      `packaging/macos/build.sh` puts the toolchain `rust-toolchain.toml`
      pins first on the PATH: on a Mac whose cargo and rustc link straight
      into stable (1.99.1), the pin was ignored and 1.99's `rust-objcopy`
      aborts (it loads `@rpath/libLLVM.dylib` from a folder it isn't in),
      so every build script and the app itself came out unstripped
      (32.5 MB, not 25.4 MB). That is Rust's bug, not ours; the release
      workflow goes through rustup's proxies and was never hit by it.
- [x] **Accounts by name** (2026-11-19, `feature-accounts-ux`): accounts
      and `default_account` in desktop.json (Kennel::accounts, lenient, kept
      as written by `unread`), a tab's own `chosen_account` in tabs.json
      (folders::Place carries it, so every reader of a tab's account sees it),
      names from added accounts and the prefix rule, Settings › Accounts with
      finding folders by name, adding (Codex's one empty folder), renaming,
      removing, new tabs' account with its question, the account submenu and
      `switch-account`, "Continue in…" onto added accounts in the session's
      folder, the brief held until an unsigned account is ready, the offers
      at 80%, at a limit stop and on the brake's toast, the new tab dialog's
      "Change", and the first run's card. After review: sessions on an
      account no place gives open with the tab picking it (Kennel::insert,
      reopen), a tab stopped off its account resumes there from its card or
      account menu ("Resume on X"), "Continue on X" always opens with X
      chosen (Places::want, every account in hand_off_accounts), and a pick
      of the default folder writes the empty variable (folders::pick_value).
      What needs a real screen is under "Accounts by name on a real screen".

- [x] **Find with case, regex and a count** (S), on `feature-find-regex`
      (2026-11-19): the find bar's counter says "3 of 12", counted from the
      newest match since past FIND_LIMIT (1,000) the oldest go uncounted
      ("1 of 1,000+"), with `grouped` (now in controls.rs) for the commas.
      "Aa" and ".*" toggles inside the field (`controls::field_toggle`,
      `H_FIELD_TOGGLE`), keys `find-case` and `find-regex` in keys.rs
      (Alt+C / Alt+R, ⌥⌘C / ⌥⌘R, Ctrl+M / Ctrl+R on Windows),
      on the key sheet and in their tooltips through `action_tooltip`.
      `term::find_query_as` takes a `FindMode` and sets case with an inline
      flag, so a capital (or `\S`) no longer turns case on by itself; a regex
      that doesn't parse (checked with regex-syntax) is `BadPattern::Invalid`
      and the counter says "Invalid regex" in muted text; one that parses but
      the lazy DFA refuses (`\w{50}` passes its size limit) is `TooComplex`,
      "Regex too complex". The DFA refuses Unicode word boundaries, so
      unescaped `\b` and `\B` become `(?-u:\b)` and `(?-u:\B)`. Known gaps
      in alacritty_terminal's search: it never returns an empty match, so
      `x*` finds only the x's and `^` or `$` alone find nothing, and a `\B`
      that starts the pattern never matches (`x\BERROR` does; a test pins
      it). `Screen::find` now walks left from each match's
      start, so matches never overlap (RegexIter found 42 and then 4 for
      `\d+`). The mode lives per tab in memory beside the last query;
      search inside's `open_at` sets it back to plain, ignoring case.
      KENNEL_DEMO steps `find-case` and `find-regex`. Tests: term.rs
      (case, regex, bad and too complex patterns, word boundaries, no
      overlap), find.rs (count and cap,
      counter width), keys and key sheet lists. Needs a real screen: the
      toggles' look and hover in every theme, their tooltips, the wider bar
      (now about 470 px) in a narrow split pane, and on Windows whether
      Ctrl+M reaches the field as itself and not as enter.
- [x] **Change count on each row** (M), built on `feature-change-count`
      (2026-11-19): a Claude or Codex tab's row ends with "+120 −30, 4
      files" for what its folder has left uncommitted against HEAD
      (`kennel::changes`: `git diff --numstat HEAD --relative` and
      `git ls-files --others --exclude-standard`, new files counted whole
      up to 1 MB, a repository with no commit yet against its index), or a
      5 px dot (`marks::dirty`) when the line has no room for it and some
      path. The tooltip (`controls::list_tooltip`) lists up to 12 files.
      `ui/changes.rs` reads one folder after another off the UI thread,
      once per folder however many tabs share it, and only when a turn
      ends or the tab exits, a tab is shown, the window comes to the front,
      a folder's branch changes (or is seen first, from `read_branches`),
      and after "Commit by session" or a restore; never on a timer. git
      gets 2 s per folder, then is killed and the row says "Not counted",
      with no dot (`Count::Uncounted` isn't dirty). A new symlink counts
      as 1 line, as git counts it, and is never followed: `lines_in` looks
      with `symlink_metadata`, leaves out pipes, sockets, devices and
      folders, and opens with `platform::never_wait` (O_NONBLOCK on Linux
      and macOS) so a file swapped for a pipe can't block the read and
      freeze every row's count. The tooltip's lines are built only when
      it shows.
      Settings › Tabs › "Show uncommitted changes on rows" (`row_changes`
      in desktop.json, on by default). Tested with real git in throwaway
      repos (staged, unstaged, deleted, new, ignored, binary, a subfolder,
      unicode and spaces in paths, no commit yet, the time limit, a link
      to a 500-line file outside the repo, a link to a pipe and a pipe
      in the folder, each under a 20 s guard) and
      headless in the whole workspace (two agent tabs sharing a read, a
      shell and a non-git folder showing nothing, a commit clearing it,
      the setting off and on). Left for a real screen: the count and the
      dot on rows in a dark and a light theme and at the narrowest
      sidebar, the tooltip's list, and how long it takes on a big real
      repository; Linux and Windows builds on their own machines.
- [x] **Ports per tab** (M, `feature-ports`): ":3000" on the row of the
      tab whose processes listen on a TCP port, a dev server in a shell tab
      or one an agent started, and a click opens `http://localhost:3000`
      through gpui's `open_url`; ":3000 +1" and the tooltip for more, ports
      from 32768 up left out (`platform/ports.rs`). Read by
      `process::listening` on every system: Linux the tree's socket inodes
      in `/proc/PID/net/tcp{,6}`, macOS `PROC_PIDFDSOCKETINFO` (the
      struct's layout checked against the SDK's header), Windows
      `GetExtendedTcpTable`'s listeners owned by the tab's job. With the
      memory readings while the window shows, only for a tab whose tree
      changed in the last 30 seconds (`Reading::procs`, a hash of its
      pids) or whose agent is working (`ui/ports.rs`). Parsing, the tree
      matching and when to read have unit tests; a real listener is found
      on a Mac. Left: a look on the real screen (a shell tab running
      `python3 -m http.server 3000`: the mark, its hover, the tooltip, a
      click opening the browser without picking the row, the row's room on
      a narrow sidebar); the Linux and Windows readers run on those systems
      (`a_tab_reads_the_port_its_dev_server_listens_on_on_every_system`),
      where they have only been built here.

- [x] **Peek at a tab** (M), on `feature-peek` (2026-11-19): `peek-tab`
      (`alt+shift+v`, `alt+cmd+v`, `ctrl+shift+f8`) held shows the tab
      left last in a card over the pane, pressed again the one before,
      from every workspace (`ui/glance.rs`, by `Tab::left`); letting go of
      the modifiers closes it. `alt` held over a row for 300 ms peeks at
      that row's tab. The card draws `terminal::still`, shrunk to fit
      (`still_size`, `fit_font`), of a capture of the live terminal,
      redone each time it notifies, through an observer that lives as long
      as the card; a sleeping tab's last screen (`sleeping_screen` in
      screens.rs); or a waking or held tab's stand-in. Keys go through an
      interceptor the card owns, so `enter` goes there and never wakes the
      sleeping card under it, and every other key closes it and goes no
      further; the peek key passes to its binding (`keys::is`). Presence
      fade, snapped under reduced motion; nothing is kept or observed once
      it is gone. Tested headless (`ui/glance.rs` tests: order, letting go,
      esc, enter, the real key, a closed tab, a click on the card, a held
      repeat, the hover's wait and a key pressed during it) and
      `KENNEL_DEMO=peek-tab`, `peek-tab=N`. After review: a key pressed
      while alt is held (heard by an interceptor that lives only while alt
      is down) ends the hover's wait until alt is let go, so `alt+j alt+j`
      with the pointer on a row never opens a card mid-typing; and with a
      card up the peek key's action lets its key-down on to the workspace
      (`step_on_press`), where a repeat (`is_held`) leaves the card where
      it is. Under X11 gpui marks no key as held, so holding the key there
      still steps at the repeat rate. After the second review: gpui says
      the pointer left a row only while the row is drawn, so a row hidden
      under the pointer (sidebar hidden, folder folded, tab closed) kept
      `hovered` and alt over the pane opened its card; each frame
      `forget_hidden_row` drops a hovered row that isn't drawn, its wait,
      and a card it opened (test: a real mouse move onto a row, the
      sidebar hidden, alt held 400 ms, no card). Still open: a card opened by hovering
      can't be clicked, since moving the pointer to it leaves the rows and
      closes it; and while a card is up the whole workspace redraws on
      each output frame of the tab it shows. Needs a real screen: the hold and release on each
      system (that a Mac and Windows report the modifiers let go while the
      key repeats), the live card's redraw cost with a busy agent, the
      alt hover beside a window manager's alt-drag on Linux, and whether
      Claude or Codex use `alt+shift+v`.
- [x] **Keyboard focus through dialogs and settings** (UI.md C6), built on
      `feature-keyboard-focus` (2026-11-19) from
      `docs/design/keyboard-focus.md`. Every tab binding goes through
      `tab_key` (`ui/keyboard.rs`), and `TabClaim` is the one list of who
      takes `tab` first: a held question, then the folder field and the
      picker's and library's search fields. The new tab dialog's branch,
      task and brief fields are stops that hand `tab` on. The modal surface
      and the popovers are `tab_group`s; settings scrolls to the block that
      holds the keys (`SettingsBlock` key contexts). A dialog opened from
      another remembers the opener by its name, and by its place in the
      tab order only when no control has that name any more (`Opener`,
      `return_to_opener`), since saving the agent form adds a row ahead of
      "Your own…"; renaming a set names the new rename button
      (`return_to_control`). The confirm draws the answer `enter`
      gives as the strong button and the ring only for the keyboard
      (`Faces`). Fields take an `aria_label` in `bare_input`, dialogs
      `Dialog`/`AlertDialog` with their title, the menu `Menu`, list rows
      `ListBoxOption` with the selected one as active descendant. Tested
      headless with the whole workspace in a gpui `TestApp` window
      (`ui/headless.rs`, `ui/focus_tests.rs`): tab and Shift+Tab round
      settings, new tab, picker, library, workspaces and the agent form,
      each claim, the held question, esc, the keys coming back on close
      and to the opener (after esc, saving the agent form and renaming a
      set), the ring after a key and not after the mouse, and
      `KENNEL_DEMO=settings,press=tab*2` / `new-tab,press=shift-tab` for
      screenshots of the ring. Followed up on `polish-a11y-names`
      (2026-11-19): every settings row is a `Group` named by its label
      (setting rows, the theme headers, sets, agents and key lines), and
      the lists a `ListBox` named like their search field (picker and
      library "Sessions", switcher "Tabs", inbox "Inbox", the file
      finder "Files", the welcome's "Recent", settings' "Sections"), their
      rows `ListBoxOption`; menu lines are `MenuItem`s, the lit one the
      active descendant, and a submenu is a `Menu` named by its line. All
      through `controls::Named` (`list_box`, `option`, `named_group`;
      gpui's own `group` is the hover group). Unit tests read each
      builder's role, name and selected state off the element
      (`a11y_role`, `write_a11y_info`); the tree itself stays untested,
      since gpui's test window builds none (`a11y_init` does nothing
      there). Needs a real screen: the whole pass with a
      keyboard only on Linux, macOS and Windows, the confirm's faces in
      light and dark themes and with Windows' main-button-first footer,
      and VoiceOver, Orca and Narrator on the dialogs and settings.
- [x] **Unfolding a folder clips its tabs below the header**: they started
      stacked under the header for a moment, showing through it. Each row coming
      out from under a header now remembers that header and is cut off at its
      drawn bottom until it rests (`Flip::clip`, `motion::cut`), so it slides out
      of it, nested folders and a header that glides included. Calm and reduced
      motion snap, as before. Unit tests in `ui/motion.rs`; `KENNEL_DEMO=unfold=N`
      folds folder N and unfolds it half a second later for a mid-motion
      screenshot with `KENNEL_SLOW`. Still needs a look on the real screen, at
      normal speed and slowed, with a nested folder.
- [x] **The link key alone underlines under a resting pointer** (2026-11-19):
      pressing ctrl (cmd on a Mac, `input::link_held`) or letting it go
      looks again at the cell under the pointer with the new modifiers
      (`TerminalView::modifiers_changed`), so a plain file name gets its
      underline and card without the mouse moving, and they go on release.
      The workspace hears the change and passes it to every tab in sight,
      since the pane under the pointer may not have the keys. A unit test
      covers when it looks again (`spots::pointer_with`). Still needs a real
      screen: cmd down and up over `src/main.rs` (no line) and over a URL
      in a shell, in a pane without the keys, and inside vim with the mouse
      on.
- [x] **Gruvbox light's accent reads weak** (2026-11-19, the last leftover
      from the revamp review): its accent is Gruvbox's faded blue `#076678`
      in place of the orange `#af3a03`, which sat beside the amber of
      waiting, so it had handed the marker, the unseen pip and the spinner
      to other colors. The blue is 5.2:1 or more on the sidebar, pane and
      popovers and keeps all three; `gruvbox_lights_accent_reads_clearly`
      checks it, and the site's theme strip copies it. Still needs a look
      on the real screen: the sidebar, a filled button, the terminal's
      selection (now tinted blue) and the timeline in Gruvbox Light.
- [x] **Race the agents** built on `feature-race` (2026-11-18), from
      docs/design/race.md: "Race the task across agents" in the new tab
      dialog (`toggle-race`), two to four lanes of Claude, Codex or either
      on another workspace's or folder's account (merged with the
      workspace accounts work: `Kennel::account_places` is the list both
      "Continue in…" and the lanes use), each an ordinary tab in its own worktree off one
      base commit (`git::add_worktree` takes the base now), made all or
      nothing after the record is in tabs.json (`Folder.race`, optional);
      the race folder's "2 of 3 done", one "all done" toast with
      "Compare", the compare view (`compare-race`) with each lane's files,
      lines, commits, commands and time, its diffs, "Copy receipts",
      "Keep this one" (cherry-pick of only the commits home doesn't have,
      then apply, `refs/kennel/race/ID/before` first and only once per race,
      home left exactly as it was when either fails, the reset named only
      after commits alone) and the tidy
      question (never `--force`, a branch deleted only at the base).
      Tested: src/race/tests.rs with real git in throwaway repos (base
      held while home moves, a refused third lane taking the first two
      back, every kind of file in the compare facts, keeps of commits,
      changes and both, a conflict and a patch that doesn't apply leaving
      home byte for byte as it was, a dirty or halfway home refused before
      any write, home on another branch, lanes that rebased onto home,
      merged it or cherry-picked its commit bringing no copies, a merge
      picking can't rebuild keeping nothing, a second keep refused with
      the first ref kept, the undo command run for real, a reset git
      refuses said, a lane whose commits add a file home ignores or
      doesn't track refused before the cherry-pick, and one whose commits
      change a file home has stopped tracking and now ignores, uncommitted
      changes that would edit or delete such a file refused with the picked
      commit taken back, a lane that turns a folder into a file refused
      while home has ignored or untracked files in it, committed or not, a
      rename that changes only case (kept when committed; uncommitted,
      refused in its own words on a disk that ignores case and kept on one
      that doesn't; one made without git mv refused, never dropped; a
      tracked file home's disk spells otherwise than HEAD, renamed in a
      file manager or in HEAD's Docs/a and docs/b, kept; run on this
      Mac's disk and on a case-sensitive APFS image through
      `KENNEL_CASE_BLIND`), a lane with a split index kept with no
      shared index written into its git folder, a lane whose folder git
      can't make leaving no branch, tidy never removing work, a sh
      stand-in agent that edits, commits and exits, and a property test of
      random lanes and keeps, 200 cases run once); desktop/src/race.rs
      for lane states from stand-in tabs that finish, work, exit and fail,
      lanes on a folder's and a workspace's account, a refused race's
      folders, an account left out (and said why) while the race's place
      sets a variable it doesn't, its lane starting on exactly that
      account's variables, the keep toast's and failure's words, a race
      finished before a restart not toasted again, and a record
      saved halfway loading as failed lanes after a restart. A race whose
      lanes were mid-turn at quit resumes as finished, so its "all done"
      isn't said when they really finish (lanes resumed on a session count
      as done, as before). Linux and
      Windows type-checked from a Mac (see the commit's check notes).
      Needs a real screen: every surface through the KENNEL_DEMO steps
      `race`, `race-add`, `race-start`, `compare`, `compare-open`, `keep`
      and `tidy` (with `task=` and `folder=` first), on Linux and a Mac;
      the lane's agent picker (a click moves it to the next choice; a
      menu may read better); side by side opening the lanes in split view;
      the toast after real Claude and Codex turns; whether a lane's
      transcript is found for the commands and time while its tab is
      still new; the keep and tidy questions with real repos and hooks
      (cherry-pick runs the checkout's hooks and signing); the keys on
      Windows (`ctrl+r` in the dialog, no compare key) and a Mac
      (`alt+cmd+r`, `shift+cmd+r`). Not in this: `open --task --race`,
      scoring lanes, racing without Git, more than four lanes. "Start" on
      a lane after a restart types the masked task the record keeps.

- [x] **A Codex test that aged out** (2026-11-19): two app tests wrote
      their Codex rollouts into a fixed `sessions/2026/11/16` folder, and
      Kennel only looks for a tab's rollout in the last few days' folders,
      so they began failing three days later. They now write into today's
      folder. Not a bug in Kennel itself.
- [x] **The mini window** built on `feature-mini-window` (2026-11-18,
      docs/design/mini-window.md): a second window (`ui/mini.rs`) listing,
      from every workspace, the tabs waiting on you, working and finished
      unseen; a click opens Kennel on that tab. Toggled by the
      `mini-window` key, the tray, View on a Mac and Settings › Background;
      `mini`, `mini_x`, `mini_y`, `mini_display` in desktop.json; resized
      with the interface size (`Workspace::fit_mini`). Unit tested (the
      rows, their order and words, the place, prefs, tray, keys, the
      settings switch) and drawn in GPUI's headless test windows only.
      Still needs a real screen. On a Mac: it stays up while another app is
      in front (`keep_up` sets the panel's `hidesOnDeactivate` to NO), over
      a full screen app and on every Space, a click or a drag on the mini
      window leaves the keys where they were (`keep_up` sets
      `becomesKeyOnlyIfNeeded` to YES), with hover and tooltips while
      Kennel isn't in front, a click on a row brings Kennel
      forward on that tab with the keys in it, the header drags it, it comes back where it
      was, and a click on Kennel in the Dock with the main window closed
      and the mini window up opens the main window
      (`platform::window::reopen_always`). On Windows: topmost, no taskbar
      button, no title bar of Windows' own above its header and five rows
      without a scroll, no focus taken when it opens, when a row's or the
      x's click lands or when the header drags it (`keep_up`: MA_NOACTIVATE
      and WS_EX_NOACTIVATE), the window following the drag as it goes and
      not only once the mouse is up, hover and tooltips while Kennel isn't
      in front. On Linux: GNOME
      and KDE "Always on top" from the header's right click, the sway and
      niri rules in the README, X11 with several monitors, the keys going
      back to the main window on X11 when its key, the settings switch or
      the start opens it, what Wayland compositors do with that request
      (GPUI expects them to refuse it), and its key
      hiding it when the tray opened it and it has the keys. Everywhere: the
      spinner holds still under reduced motion, the theme follows with the
      main window closed, closing the main window with nothing running
      quits with it, a display unplugged brings it back at the main one's
      top right, and a change of interface size resizes it in place.
- [x] **The launch check's Codex lookup off the UI thread** (2026-11-19,
      `polish-codex-lookup`). `sessions::rollout_in` looks first in the
      three day folders a UUIDv7 id's time names (`rollout_on_its_day`:
      the UTC day and one either side, as Codex files by local day), then
      walks. Waking a Codex tab whose place gives another account than it
      last ran on asks `launch::moved_from_with`, which leaves any whole
      walk of a `sessions/` to its caller: `Workspace::find_rollout` runs
      it with `background_spawn`, keeps the tab asleep meanwhile (no blank
      start, no failure, a second wake ignored), hands the answer to
      `Kennel::rollouts` and starts the tab again with its own task; the
      wake takes the answers, so none goes stale. Tests: the day-folder
      path (UTC day, a day either side, a misfiled rollout only the walk
      finds, a v4 id), moved_from_with naming the folder to walk, and a
      tab waiting asleep through two walks and then failing with the way
      back. Still synchronous, with only the day-folder speedup: the
      "Copy resume command" menu item and the account checks while
      dragging or editing a folder (`session_dir`, `trial`), which walk
      only for a tab already off its account. Still needs a real screen:
      wake such a tab on a big `~/.codex` and see the window keep moving.
      `a_codex_tab_whose_files_can_be_read_never_takes_a_rollout_by_time`
      fails on this Mac on main too, unrelated.

- [x] **Sound and the count on the app icon** rebuilt on `redo-sound-badge`
      (2026-11-18) after `feature-sound-badge` failed review. The sound goes
      through `send_news` (`notify::say`), so the settings, the snooze, the
      5 second gap and focus decide it as they do a notification, and no
      tab on screen in a focused window plays it; `notify::Chimes` plays
      one for tabs finishing together. Off by default. Quiet while Windows
      is in quiet time or a presentation (`SHQueryUserNotificationState`)
      and while a Linux notification server says it is inhibited or
      GNOME's banners are off; macOS has no public Focus state. The count
      (`ui/badge.rs`) is the tray's waiting tabs: a Dock badge, a flashing
      taskbar button, the Unity launcher entry signal on the session bus
      notifications already use. Linux and Windows type-check and pass
      clippy from a Mac (cross `cargo clippy` with stub C headers and
      pkg-config). The sounds are Kennel's own now (see "Kennel's own
      sounds" above). Still needs a real screen: hear them on Linux and
      Windows, see the Dock badge on Kennel.app, the flash on a Windows
      taskbar, a number in a Linux dock, and check Do Not Disturb holds the
      sound on KDE, GNOME and Windows. Still open: a number on the Windows
      taskbar (an overlay icon per count), a sound file of your own
      choosing, and Focus on macOS.
- [x] **An account per workspace** (2152f37): a workspace's `env` and
      `account` in tabs.json, layered under its folders' (`folders::env_at`,
      `Place`); the switcher's account list and `a`, the workspace
      environment dialog, "Account…" for a folder (an empty
      `CLAUDE_CONFIG_DIR=` for Kennel's own under a workspace on another
      account); changing a workspace's account, moving tabs or folders to a
      workspace on another account and deleting a workspace ask once and
      keep each Claude and Codex tab with a session on its account
      (`Kennel::keeps_for`, `apply_keeps`); running tabs read sessions,
      brake, meter and usage from the account they started on
      (`Kennel::tab_roots`); new tabs, the picker's and library's `acct:`,
      `place_for`, reopening, "Continue in…", the meter with no tab, sets
      and `why`/`log`/`usage` (`why::accounts`) follow the workspace.
      Merged with main's doorbell: a tab's request to open a tab names the
      workspace and account it opens on (`callers::opens_in`), and one for
      a session on any workspace's account is let through
      (`callers::account_known`). An empty `CLAUDE_CONFIG_DIR` or
      `CODEX_HOME` never reaches a tab (`launch::unset_when_empty` in
      `Launch::command`, `env -u` in the resume command), since Claude's
      own code reads an empty one as a path, not as unset.
      Unit tested: tabs.json round trips (a file from before workspace
      accounts saves byte for byte, a lone Main with an account is written,
      hand-edited `env` and `account` load leniently), env layering Kennel <
      workspace < folder chain, naming and `unique`, every keep path and
      that asking changes nothing, running tabs and a Codex tab with no id
      yet, the label cache, sets, hand-off ordering and `why` reading a
      workspace's account. Not yet tried on a real screen (see "Workspace
      accounts on a real screen" under "Next up").
- [x] **A tab loses its chat when its folder's account changes under it**
      (2152f37, bug): editing a folder's variables, deleting a folder and
      moving one in the sidebar now ask first when a Claude or Codex tab
      with a session, asleep or running, would change account
      (`Kennel::account_shifts`, `Confirm::LeaveAccount` with an
      `AccountChange`); "Keep it" changes nothing and brings the
      environment dialog back as typed. So does moving a tab up or down
      past its folder's edge, from the keys or its menu (`Kennel::step_tab`,
      `AccountChange::Step`), and "Move to new folder"
      (`AccountChange::NewFolder`); each question names only the tabs whose
      account changes. Changing a workspace's account brings its dialog
      back too. A keep checks each folder it gives a variable against every
      tab that minds, so a second tab in that folder on another account
      never moves (`Kennel::keep_by_folder`). A tab counts as on the
      account its session is on (`Kennel::session_dir`: where it started
      while it runs, else where its transcript is), never just where it
      sits, and one already off its account is never asked about or kept
      on the wrong one. Merged with main's `TabSpec::account` and
      `launch::moved_from`: the launch looks for the session under the
      account the tab last ran on, then every account Kennel knows, and a
      tab whose session is elsewhere fails with "Move back" to a workspace
      or folder on that account instead of starting an empty session. A
      tab opened, forked or brought back from a session records that
      session's account at once. Unit tested against throwaway homes with
      real transcripts; the questions and the message still need a real
      screen.
- [x] **`critique-fix-0` rebuilt** on `redo-critique-fix-0` (2026-11-18), on
      top of split view, workspaces and the account labels, each fix with a
      test that fails without it:
      - A1: the new tab dialog says which sidebar folder the tab goes in,
        for the folder enter really opens, with "Change"; when the active
        folder's variables set something, a path outside where its tabs
        work no longer joins it and its account (a folder that sets none
        is joined as before), only a folder of the workspace on screen is chosen for a
        path, and the account line under the run choice follows the same
        folder (`tabs::dialog_folder`, `new_tab::tab_joins`).
      - A6: on macOS input in any app counts as being here, from
        CoreGraphics, and a locked screen as away (in testing); Linux and
        Windows stay on Kennel's own keys.
      - A14: a toast holds while the keys are on its button.
      - A17: the pane header and the tab row count CJK and emoji at their
        drawn width.
      - A18: menus and submenus stay inside the window.
      - A19: a crash says its exit code in the status tooltip and the
        session list.
      - A23: a Claude tab's share counts the sessions before its `/clear`s
        after a restart, from Claude's continued-in records
        (`launch::claude_earlier`, landed on main since), so nothing new
        goes in `tabs.json`, unlike the first attempt; Codex tabs still
        count from the restart. Each project folder is read once for all
        its tabs, only transcripts written in the window are read
        (`launch::Clears`), and asleep tabs wait until they wake; a test
        checks the share and the brake after a restart.
      - A25: tabs no longer get Kennel's launch activation token; raising
        the window on niri is its own item above.
      The first attempt's source-reading tests (`include_str!` on the
      code) were left out; the logic they guarded is unit tested instead.
      The review's second round is done too: A14's focus bookkeeping
      (`toasts::keys_moved`) and A17's row clip (`tab_row::name_clipped`)
      are tested as helpers the wiring calls; the wiring itself has no test,
      as Kennel has no GPUI view tests.
- [x] **The approved fixes from the persona reviews**, landed on
      `land-review-fixes` (2026-11-18) on top of split view and workspaces.
      Unit tested on a Mac; the Windows and Linux parts are only
      type-checked there, and what is left to try is the open item "Try the
      review fixes of 2026-11-18 on a real PC" above. The hashes below are
      the branch's before it merges; a rebase changes them, so search the
      log by the commit message if one is missing. What each branch fixed:
      - `critique-fix-1` (7952146, 8e4d146, 23c39fb, 3e91840): a Claude or
        Codex tab moved off the account its session is under (dragged out,
        its folder deleted, the folder's `CLAUDE_CONFIG_DIR` or
        `CODEX_HOME` changed) no longer wakes into a blank session under
        the other account: tabs.json keeps the account (`account`), waking
        fails with "Move back" and "New session", deleting such a folder or
        saving such an environment asks, and "Copy resume command" names the
        right account. Moving back reaches a folder in another workspace and
        takes the tab there; a move main already asked about (the
        LeaveAccount question) isn't toasted again. Codex tabs learn the
        rollout their own Codex holds open on Linux and macOS
        (`open_files`), follow `/new` and `/resume`, and never take a
        `codex exec` or sub-agent rollout.
      - `critique-fix-3` (b35f922): OSC 52 copies from vim, tmux or Codex
        reach the clipboard behind a setting, with a toast naming the tab;
        programs can never read the clipboard.
      - `critique-fix-4` (6606c52, 5ffd29b, 04b6fee): the window opens where
        it was, on the same display, maximized or full screen again; on X11
        with several monitors at the top left. Its Linux font fallback was
        left out, since main's own (any installed monospace family) already
        covers it; only the packages' JetBrains Mono recommendation landed.
      - `critique-fix-5` (1d8ed38): on Windows an agent installed while
        Kennel runs is found without a restart.
      - `critique-fix-6` (9834d07): on Windows Ctrl+C and a right click copy
        a selection, a right click with none pastes, and Ctrl+V pastes.
      - `critique-fix-7` (4ce1d4a, its two commits as one): pasting an image
        in a Claude or Codex tab presses the agent's image key; other tabs
        say which key to press. The right-click paste from fix-6 goes the
        same way.
      - `critique-fix-8` (1f05e41, 1e93252, 8c8c13d): "Continue at the
        reset" keeps a tab its brake holds or that is busy, reads the zone
        Claude names, never stops a tab over an old limit message still in
        view, and a busy tab its brake let go is looked at five times a
        minute apart before Kennel leaves it.
      - `critique-fix-9` (b8ff6bf): `kennel-desktop why` reads
        FILE:LINE:COLUMN.
      - `critique-fix-10` (c90de73, from `critique-fix-10-rebuilt`): undo
        leaves out key and token files and writes CACHEDIR.TAG. The rest of
        the first `critique-fix-10` (no copies of ~/.ssh and other key
        folders, out of Time Machine) was on main already.
      - `critique-fix-13` (81d370d): snoozes are saved in tabs.json and
        outlast a restart; a snooze stays with its tab when loading puts
        each workspace's tabs together (`spaces::tidy` returns the order).
      - `critique-fix-14` (565905f, d6c5107, 43ef617): installing again on
        Windows keeps the old Kennel until the new one is in place, and an
        install stopped halfway brings it back.
      - `critique-fix-15` (e1e7baa): a Codex tab on a mini model counts a
        fifth toward its share.
- [x] **Programs in a tab can't drive Kennel through its socket**
      (`fix-doorbell-security`, CRITIQUES A3). Kennel asks the system who
      rang (`ipc::caller`: the parents, the KENNEL variables, and the
      responsible process on macOS, the cgroup on Linux, the tab's job on
      Windows) and `doorbell::judge` tells you from a tab. From a tab,
      `open` and `why --open` wait for your yes (starts on "Don't open",
      `y` doesn't answer, one at a time, a minute's quiet after a no), and
      `quit` is refused; focus, `tabs`, `waiting`, `events` and the status
      line still work, and usage reports count only for the tab whose
      per-run secret (`KENNEL_TAB_TOKEN`) they carry, on its started
      account. After review: only the four variables Kennel sets on tabs
      mark a caller (`platform::TAB_VARS`), the question names the tab by
      its processes, never the token, and shows the whole task, the name,
      the sidebar folder and its account, and a session's title from its
      transcript; it takes no yes or focus move until it has been drawn
      and the keys have been quiet for a second (`confirm::HOLD`); a quit
      over the socket asks while tabs run, is held the same way and takes
      no `y` (`ConfirmDialog::is_from_outside`),
      `--force` included (`Quit::decide`), since `launchctl submit`,
      `systemd-run` or a scheduled task escape every check; tokens go when
      a run ends, and a report counts only for a running, bridged Claude
      tab on its started account. After the second review: the task box
      says the task's size and when some of it is below; a tab's request
      is refused for more than two blank lines in a row, a run of more than
      40 spaces, or a character that hides (bidi, zero-width, tags,
      variation selectors) in any field (`Open::check_from_tab`,
      `Resume::check_from_tab`), and for a session outside Kennel's and the
      sidebar folders' accounts (`callers::account_known`). After the
      third review: a click is heard by the window itself
      (`confirm::every_press`), since the scrim keeps it from the
      workspace's root; a joiner or variation selector inside an emoji
      passes (`text::HiddenRun`, in the core library since session titles
      use it too); a double quote in a quoted name shows as
      its code (`doorbell::quoted`). Tested on a Mac: unit tests of judge
      and the wire, a gpui test window clicking a held question through
      its scrim, the requests end to end through the real socket, and the
      macOS lookup against a child process with a tab's variables. Still
      to do: try the question (the task box and its "More below" line,
      the hold reset by typing or a click) on a real screen;
      compile and run the Linux and Windows lookups (`linux/ipc.rs`,
      `windows/ipc.rs`, `process::tab_holding`) with `scripts/check.sh
      --all`, and on Linux check a Kennel started from the desktop gets a
      cgroup of its own. Not fixable in Kennel alone: a command started
      through the system (above) can still open a tab without asking, and
      any program running as you can read a tab's token from its
      environment and send made-up usage for it.
- [x] **Doorbell tests no longer depend on timing margins**
      (`fix-doorbell-security`): the tests wait on sync points (the slow
      caller's first bytes, the order callers are heard in) and give the
      doorbell waits longer than any test takes, then check the slow or
      silent caller is still being heard, in place of `elapsed < WAIT / 2`.
      20 runs in a row passed on a Mac with a release build running beside
      them (load average about 30).
- [x] **The doorbell tests' callers wait as long as the doorbell does**
      (`polish-doorbell-test`): `only_so_many_callers_are_answered_at_once`
      failed under load because its caller still gave up after the real
      2 second WAIT while 16 answers were being written. The tests' `ring`,
      `tabs`, `events` and `read_line` now wait LONG (`Calling`, the
      caller's side of `Hearing`), so only a Kennel that really said
      nothing fails one; what each checks is unchanged, and the refusal
      comes as soon as the 17th caller is heard, a sync point, not a time.
      30 runs in a row passed on a Mac with a release build beside them,
      then 120 more with four copies at once (load average up to 68).
      Nothing here needs a real screen.

- [x] Two tabs side by side, and more: split view of up to four tabs,
      dragging tabs and panes into it with a preview, and workspaces of
      their own folders, tabs and layout (docs/design/splits-and-workspaces.md).
      Built and unit tested on a Mac; the checks that need a real screen
      are the three "on a real screen" items under "Next up".

- [x] Desktop app on GPUI, folders, settings page, font zoom, color emoji
      (7dd5e95)
- [x] **Terminal settings** (S-M): Settings › Terminal with the font family
      (installed monospace fonts, by name), size, line height, cursor shape and
      blink (stops 10 s after the last key), and scrollback length (1,000 to
      20,000 lines, with what it costs in memory). Linux's font list falls back
      past JetBrains Mono. Unit tested; still to try on a screen: each choice
      reaching open tabs, the blink stopping, a long font list wrapping, and the
      Linux fallback on a system without JetBrains Mono.
- [x] Spinner no longer sticks when Claude's idle report is split or lost
      (4632b48)
- [x] Clickable links, OSC 8 hyperlinks (5c6db27)
- [x] App icon, install script, release tarball for friends (337d04f)
- [x] Ghostty's env vars no longer leak into tab shells (9141d1b)
- [x] Motion with gyotaku's spring: sidebar slide, rows glide, folders fold,
      new rows ease in (2327b49..4e06196)
- [x] Find in the terminal, Ctrl+Shift+F (b9723f7, 35a7849, 0ffc4d9)
- [x] Quick switcher, Ctrl+Shift+K; plain Ctrl+K is kill-line in Claude,
      Codex and the shell (70cc755, a77d101)
- [x] One window only: a second launch focuses the open one (f0b58af)
- [x] Desktop notification when a background tab finishes or waits on you,
      switch in settings (56f909b, f7900af, 0995269)
- [x] Closing the window keeps agents running; `kennel-desktop open DIR`
      adds a tab from a terminal (a24d60d, 8c6c03c); `open --task`, `--agent`
      and `--folder` start it on a task, from scripts, editors and your own Git hooks
- [x] Any coding agent CLI as a tab, with presets; per-folder environment
      for a second Claude or Codex account (08bda1a..925e51e)
- [x] Memory per tab, auto-sleep for idle tabs, Alt+Shift+Z sleeps them now
      (43737f4..8495761, 1c5795f)
- [x] Idle tabs sleep when memory runs low, longest idle first, one at a time
      (ui/tight.rs). Built and tested on a Mac, where the memory pressure
      level and libdispatch's memory pressure source were read for real.
- [ ] **Memory running low, on Linux and Windows** (S): `tight()` in their
      memory.rs (`/proc/pressure/memory` and `MemAvailable`;
      `GlobalMemoryStatusEx`) has not been built or run there: run
      `scripts/check.sh --all`, then fill a machine's memory with idle tabs
      awake and see them go one at a time. Neither says so between readings
      yet (`tight_signals` is None): a PSI trigger on `/proc/pressure/memory`
      and a thread on `CreateMemoryResourceNotification` would let a hidden
      Kennel hear it there too, without a timer.
- [x] scripts/bench.sh, a Numbers section, a 20 MB xz tarball
      (e1274fe..e6c10f1)
- [x] Reopen closed tabs, Ctrl+Shift+T and "recently closed" in Alt+G; Alt+U
      goes to the tab that needs you (301e820..3261b85)
- [x] Hide sleeping tabs, Alt+Shift+H; drop files on a tab to paste their
      paths (1a6bdaf..294b941)
- [x] Git branch on each row, new tab in a worktree (0f4f834..f8c07bd)
- [x] Search inside every session, tab in Alt+G (06e9263)
- [x] Claude and Codex usage limits and memory, Alt+L, without a login token
      (a8dfba0)
- [x] UI revamp: 31 themes with a dark and a light pick and an accent, a
      live theme gallery, new status marks, shared controls, and every
      surface redone (dfa3e95..ca912d7)
- [x] Resizing without a SIGWINCH storm: the open tab's program hears at
      most one size every 100 ms of a drag and then the last one, and hidden
      tabs take the size when shown; the timing tested with a stand-in in a
      real terminal that logs each size it hears. Left: see "Check resizing
      on the real screen" under Next up
- [x] Settings › About shows Kennel's footprint and copies it as Markdown;
      scripts/soak.sh and its stand-in agent check Kennel stays the same size
      for hours (the full runs and the card on a real screen are in the launch
      checklist)
- [x] `kennel-desktop log [FOLDER] [--since] [--file] [--json]`: what every
      session did in a project, newest first like `git log`, with every
      command whole, its agents' too; tested on a Mac with written
      transcripts. Left: Linux and Windows, and real histories
- [x] A turn's receipt as Markdown for pull requests: `m` in the inbox and
      the timeline, "Copy as Markdown" there, `log --markdown` and `--until`;
      the formatter and log's receipts tested with written transcripts on a
      Mac. Left: a look at the hint and the button on a real screen, Linux and
      Windows, and a per-turn share of the window (only the tab's is known)
- [x] `kennel-desktop lsp`: who wrote a line as a hover in any editor with
      a language client, "unknown" below why's confidence, code lenses that
      open the session; tested by scripted sessions over pipes on a Mac.
      Left: a real editor, Linux, and Windows (stdin and stdout in a
      program with no console window of its own)
- [x] Copy from programs (OSC 52): what Codex, nvim or tmux copy reaches
      your clipboard, up to 1 MB, with a toast and a switch in settings;
      programs can't read it back. Tested by feeding the escape to the
      terminal; not yet tried with real programs on a screen
