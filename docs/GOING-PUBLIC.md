# Going public

The steps for the owner on the day the repository turns public, in order.
The files these steps use are already in the tree (`.github/`); nothing
here is turned on until you do it.

## 1. Before the switch

- [ ] Every other box in TODO.md's launch checklist is ticked.
- [ ] Decide on the history (below) and, if squashing, do it first.
- [ ] Delete the remote branches that shouldn't go public with the repo
      (`git branch -r`: `landing-redesign`, `port/*`, `worktree-*` and the
      rest). A public repo shows every branch and its commits.
- [ ] Decide whether the `tui-archive` tag stays. AGENTS.md points to it, so
      keeping it is the default.
- [ ] Decide on a private contact for the code of conduct. CODE_OF_CONDUCT.md
      says reports can go "privately to the maintainer listed in the
      repository", and no address is listed anywhere yet. Either add one
      there or point it at a contact form.

## 2. The history: keep it or squash it

**Keep it.** Every commit stays, with its date, author and message: the
record of how kennel was built, which counts for a project people are asked
to trust with undo. `git blame` keeps working, and nothing needs a force
push. What goes public with it:

- The first commit (`b8691870`) and `bb4ad29f` hold a sample `tabs.json`
  with real paths from the build machine (other project folder names and
  session ids under `/home/...`). They are gone from the current tree.
- Older commits name other apps in TODO.md and the benchmark docs, which the
  "No names" rule now forbids.
- 66 commits on `main` carry a second author identity and its email
  address. Make sure that identity agrees to being public.

**Squash it.** One first commit with today's tree, so none of the above is
public. The cost: the history of every line is lost for good, existing
clones, worktrees and branches no longer share history with `main`, and
it takes a force push to `main` (the only time; branch protection comes
after). Keep the old history in a private copy (`git clone --mirror` to a
private repo or a local folder) before pushing. The `tui-archive` tag
points into the old history, so it moves to the private copy too.

## 3. GitHub settings to turn on

Under the repository's Settings:

- [ ] **General**: make it public (Danger zone, "Change visibility").
- [ ] **General › Features**: Discussions on. Keep the default categories
      "Q&A" and "Ideas"; `.github/DISCUSSION_TEMPLATE/` holds the forms for
      both, and `ISSUE_TEMPLATE/config.yml` links to them by those slugs
      (`q-a`, `ideas`).
- [ ] **General › Social preview**: upload the site's link preview image,
      1200 x 630. It is drawn by `site/app/opengraph-image.tsx` at build
      time: `bun run build` in `site/` writes it to `site/out/opengraph-image`
      (a PNG without an extension; add `.png` when uploading).
- [ ] **Actions › General**: "Require approval for first-time contributors"
      for fork pull requests (the default for public repos; check it).
      Workflow permissions: "Read repository contents".
- [ ] **Code security**: private vulnerability reporting on (SECURITY.md and
      the issue chooser's "Report a security problem" link need it),
      Dependabot alerts and Dependabot security updates on. Version updates
      come from `.github/dependabot.yml` by themselves once the repo is
      public.
- [ ] **Branches** (or Rules › Rulesets), for `main`: require a pull request
      before merging, require the status checks to pass (pick them after
      the first run of `checks`: the three `desktop (...)` jobs,
      `core library on stable`, `cargo deny` and `site`), block force pushes
      and deletion. Leave "Allow administrators to bypass" on only if you
      want to keep pushing small fixes straight to `main`.
- [ ] **Labels**: create them from `.github/labels.yml` with the command in
      CONTRIBUTING.md ("Labels"), then delete the defaults it doesn't list
      (`duplicate`, `invalid`, `question`, `wontfix`) if you don't want them.

The site's pinned Next.js 16.4.2 has a published security advisory and
should be upgraded; Dependabot's security update will offer it once alerts
are on. `next build` stops with an upgrade prompt only when a coding agent
runs it, not on CI runners, so the `site` check is not blocked by it.

The first run of `checks` is the first time the tests run on GitHub's macOS
and Windows machines. If one of them fails for a reason that is about the
machine and not kennel, fix it before making that job required.

## 4. Launch-day order

1. Squash or keep the history (section 2), delete stray branches.
2. Make the repository public and turn on the settings in section 3.
3. Push a commit or open a pull request so `checks` runs, then make its jobs
   required in the branch rule.
4. Cut the release (AGENTS.md, "Cutting a release"; docs/RELEASING.md): the
   tag, the built files, the GitHub release with the changelog's notes.
5. Deploy the full site (`bun run deploy` in `site/`) and update
   `latest.json`, so the one-line installer finds the release.
6. Install with the one-line installer on a clean machine or user.
7. Add the site to the search engines' webmaster tools and submit the
   sitemap (TODO.md, the site's checklist).
8. Open the first good first issues from small TODO.md items, each with
   where in the code to look.
9. Then announce it.

## Before the first public push

`.github/workflows/ci.yml` runs on pull requests and by hand only while the
repo is private, so pushes to `main` spend no Actions minutes. Once the repo
is public, add this back under `on:` so every push to `main` is checked too:

```yaml
  push:
    branches: [main]
```
