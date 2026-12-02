# kennel.dev design spec

The flagship page of the Kennel brand. BRAND.md says what the brand is and
why; this file says exactly how the page is built. When the two disagree,
fix whichever is wrong; don't improvise a third answer.

## Art direction in one paragraph

A quiet house at night. The page is plain black (white in the light
theme), ruled like a sheet, and each section's own light pools behind its
drawing. Big, soft, tight Funnel
Display headlines; plain Funnel Sans; Martian Mono for anything a machine
would say. Each section is a tab of Kennel, labelled like one, and each
has one live drawing of the app that you can touch: a window you can use,
a wall of sessions you can search, a plug you can pull, a house you can
put to bed, a stack of notifications you can jump through. Amber appears
only where something waits on you. When you stop, everything settles and
stops.

## Files

| What | Where |
| --- | --- |
| tokens, type classes, focus, loops, entrances | `app/globals.css` |
| fonts, metadata | `app/layout.tsx` |
| section order | `app/page.tsx`, numbers in `lib/sections.ts` |
| background | the body's own (`bg-background`); section light in `components/ui/glow.tsx`, the hero's silk in `components/hero/silk.tsx`, their shared budget in `lib/gpu.ts` |
| nav | `components/site-nav.tsx` |
| the release offered (version, announcement, download links, system detection) | `lib/release.ts` |
| the GitHub star count | `lib/stars.ts` (`useStars`, `formatStars`) |
| the download row (hero and the last section) | `components/download/download.tsx` |
| primitives | `components/ui/*` (below) |
| sections | `components/sections/*.tsx` |
| loop helpers | `lib/use-visible.ts` (`useVisible`, `useSeen`, `usePrefersReducedMotion`), `lib/ticker.ts` (`useTick`, `BRAILLE`), `lib/use-hotkey.ts`, `lib/use-first-look.ts` (`useFirstLook`, `lookedAt`: a demo's one nudge per visit) |

### Primitives (`components/ui`)

| Component | Use |
| --- | --- |
| `Wrap` | the content column: max 1232 px, 20 px side gutter on phones, 32 px from `sm` |
| `Rails` | the two dashed page rails (already in `page.tsx`) |
| `Dashes` | a dashed hairline (`vertical` for upright), the rails' and rules' 10/6 dash |
| `Section` | a section: a full-width dashed rule, and its name for screen readers. Spread `{...SECTIONS.x}` into it. |
| `LitMark` | hollow ring that lights into a lamplight dot |
| `SectionHead` | rising H2 lines + lede (`<b>` opens the lede in chalk) |
| `RiseLines`, `Reveal` | the two entrances (see Motion). Elements inside `lines` need a `key`. |
| `Button`, `ButtonLink` | `kind`: porch / pane / quiet; `size`: md (36) / lg (44); `hotkey="d"` shows the keycap and binds the key; `trail={<Arrow />}` nudges 2 px on hover |
| `Key`, `Keys` | keycaps: `<Keys keys="alt+shift+z" />`, `tone="porch"` inside a porch button |
| `StatusMark` | working / waiting / running / asleep at sm 10, md 12, lg 16, xl 22; `halo` on waiting; `tone="page"` outside app drawings (running turns ash; in app drawings it is `app-muted`, as the app's running dot is gray) |
| `Braille` | the braille spinner from the shared ticker, `active` from `useVisible` |
| `AgentGlyph` | Claude / Codex / shell glyphs |
| `AppWindow`, `Island`, `LAYER` | the frame every app drawing lives in (the chrome's plane), the pane as an island on it, and the class for what floats over it |
| `Icon`, `UnseenPip`, `AppKeys` | inside app drawings: Lucide at Kennel's 1.75 stroke and the app's sizes (16, 14, 12, 18), the finished-unseen pip, the app's one-chip keycap |
| `Marquee` | eases to a stop on hover/focus, back up on leave, runs only on screen, parks on a whole device pixel so its items' 1 px edges stay sharp; `held` stops it from outside with the same glide |
| `useCopy`, `CopyIcon` | copy text and say so for 1.6 s; the copy icon crossfades to a check |
| `Wordmark`, `PorchDot` | logo; the porch full stop (hero H1 and install H2 only) |
| `Arrow`, `Chevron`, `GitHubMark` | drawn icons; never type arrow glyphs |
| `Live` | pauses CSS loops inside while off screen; render prop gives the flag for JS loops |
| `Callout` | a pencilled note beside a drawing: lowercase `t-label` in ash and a loose drawn arrow (1.5 px) whose tip sits on the point you give it; `dir` up-right / down-left / down-left-long; `shown` fades it in (220 ms wake) and out (600 ms sleep) |

If a primitive is missing something, wrap it in your own file; don't fork
it. Tell the integrator what you'd change in it.

## Color tokens

CSS variables on `:root`, mirrored as Tailwind colors (`bg-night`,
`text-ash`, `border-rule`, ...). Values and contrast in BRAND.md.

| Token | Tailwind | Use |
| --- | --- | --- |
| `--night` | `night` | page |
| `--graphite` | `graphite` | page panels (`.panel`) |
| `--pane`, `--pane-hi` | `pane`, `pane-hi` | buttons, keycaps, chips; hover |
| `--rule`, `--rule-hi` | `rule`, `rule-hi` | hairlines |
| `--chalk`, `--ash`, `--smoke` | same | text by importance |
| `--soot` | `soot` | sleeping outlines |
| `--porch`, `--porch-hi`, `--ember` | same | waiting / the one action / focus |
| `--lamp` | `lamp` | lit, working |
| `--pilot`, `--flare` | same | app drawings only |
| `--app-side` (chrome), `--app-bg` (pane), `--app-raised`, `--app-field`, `--app-overlay`, `--app-fg`, `--app-muted`, `--app-asleep`, `--app-line`, `--app-edge`, `--app-float-edge`, `--app-selected`, `--app-hover`, `--app-warn`, `--app-wash`, `--app-working`, `--app-unseen`, `--app-accent`, `--app-ok`, `--app-danger`, `--app-scrim`, `--app-shadow` | `app-*` | inside `AppWindow` only: Kennel's own theme in the dark, kennel light in the light, from `desktop/src/ui/palettes.rs` through `theme.rs`'s derive; change them with the app's |

The old names (`bg-raised`, `text-subtle`, `--k-*`, ...) and the old
classes (`.surface`, `.toast`, `.rise`, `.line-in`, `.flicker`) are gone;
use the tokens above.

## Type scale

Classes in `globals.css`. Sizes are fluid between 390 and 1440 px.

| Class | Face | Weight | Size | Leading | Tracking | Use |
| --- | --- | --- | --- | --- | --- | --- |
| `.t-hero` | Funnel Display | 500 | 48 → 116 px `clamp(3rem, 1.1rem + 6.6vw, 7.25rem)` | 0.92 | -0.045em | the H1, once |
| `.t-h2` | Funnel Display | 500 | 36 → 68 px | 0.98 | -0.035em | section headings |
| `.t-h3` | Funnel Display | 500 | 22 → 28 px | 1.12 | -0.022em | sub-heads, big card titles |
| `.t-title` | Funnel Display | 500 | 19 px | 1.3 | -0.012em | card and row titles (16 px in dense grids) |
| `.t-lede` | Funnel Sans | 400 | 17 → 19 px | 1.55 | -0.006em | section ledes, ash; `<b>` = 500 chalk |
| `.t-body` | Funnel Sans | 400 | 16 px | 1.6 | 0 | reading text, ash |
| `.t-small` | Funnel Sans | 400 | 14 px | 1.55 | 0 | captions, card text, ash or smoke |
| `.t-label` | Martian Mono, wdth 87.5 | 400 | 11.5 px | 1.4 | 0.01em | lowercase labels, section tabs, eyebrows |
| `.t-data` | Martian Mono, wdth 87.5 | 300 | set per use (44 → 76 px for stats) | 1 | -0.045em | numbers, tabular |
| `.t-code` | Martian Mono, wdth 87.5 | 400 | 0.875em | inherit | 0 | inline commands and paths |
| keycap | Martian Mono, wdth 87.5 | 500 | 10.5 px, 18 px tall | 1 | 0 | `Key` |
| app text | JetBrains Mono (`font-term`) | 400 | 11-13 px | 1.5 | 0 | inside `AppWindow` only |

Headings get `text-wrap: balance`, paragraphs `pretty`. Measures: ledes
44-48ch, small text 52ch. Never set body text in mono, never bold a
headline, never uppercase a label.

## Spacing and layout

- 4 px base grid. Common steps: 4, 8, 12, 16, 24, 32, 48, 64, 96, 128.
- Content column: `Wrap`, max 1232 px including gutters (1168 px of
  content at desktop). Rails sit on its outer edge,
  `max(10px, calc(50% - 616px))`.
- Section rhythm: rule, 48 px label row, then
  `pt-[clamp(2.5rem,5vw,4.5rem)]` to the heading, and
  `pb-[clamp(5rem,9vw,8.5rem)]` to the next rule.
- Two-column sections split copy : drawing at about 1 : 1.15, align
  centres, and alternate which side the drawing is on.
- Phones (390): one column, 20 px gutters, drawings full width and
  allowed to scale down (`transform: scale` around a fixed design width is
  fine for app drawings); no horizontal page scroll, ever. Horizontal
  rows (marquees, tabs) scroll or loop inside their own box.

## Surfaces

- `.window`: app drawings. Radius 14, ring white 9%, inset top white 6%,
  shadows `0 1px 1px /40%`, `0 32px 80px -24px /80%`, `0 12px 28px -16px /50%`.
- `.panel`: page panels. Radius 12, graphite, ring `--rule`, inset top
  white 3.5%.
- Chips: radius 6, graphite, ring `--rule`. A dashed `--rule-hi` border
  marks "and anything else".
- Nested radii are concentric: outer = inner + padding.
- Images and drawings get no extra outline; the ring is part of `.window`.

## Focus

One ring everywhere, from `globals.css`: `outline: 2px solid var(--porch);
outline-offset: 3px`. `.on-porch` (porch buttons) turns it chalk. Fields
ring their wrapper (`.field:has(:focus-visible)`, offset 2 px). Rows packed
inside a panel (menus, tab strips, sidebar rows) add `.focus-inset`, which
draws the same ring 2 px inside their edge. The ring is only an outline:
a control keeps its own ring and lip (box-shadows) while focused. Inline
text links take the key radius (4), so their ring isn't a hard box. Never add
`ring-*` or box-shadow on focus; never `outline: none` without a
replacement. Every interactive thing in a drawing must be reachable and
show this ring.

## Motion

### Tokens

| Token | Value |
| --- | --- |
| `--ease-wake` | `cubic-bezier(0.22, 1, 0.36, 1)` |
| `--ease-ui` | `cubic-bezier(0.23, 1, 0.32, 1)` |
| `--ease-move` | `cubic-bezier(0.65, 0, 0.35, 1)` |
| `--ease-sleep` | `cubic-bezier(0.45, 0, 0.25, 1)` |
| `--dur-press` / `--dur-hover` / `--dur-wake` / `--dur-reveal` / `--dur-sleep` | 120 / 150 / 220 / 700 / 1600 ms |
| default spring | `{ type: "spring", bounce: 0, duration: 0.4 }` |
| thrown spring | `{ type: "spring", bounce: 0.2, duration: 0.45 }` (after a drag release only) |
| stagger | 60-90 ms between items, never more than 6 items |

Tailwind: `ease-(--ease-wake)`, `duration-(--dur-wake)`.

### What moves

- **Entrances, once each**: H1/H2 lines rise from their clip
  (translateY 105% to 0, 700 ms wake, 90 ms per line); a drawing lifts
  14 px and fades in (600-700 ms wake). Nothing else fades up on scroll:
  paragraphs, lists and cards just appear.
- **Wake** (a mark or pane turning on): 220 ms wake curve, scale 0.2 to
  1 plus opacity. **Sleep**: 900-1600 ms sleep curve, opacity first.
- **Presses**: scale 0.97, 120 ms. Hover color: 150 ms. Hover nudge of a
  trailing arrow: 2 px.
- **Marquees**: `Marquee`, 20-32 px/s, ease to 0 in about 0.7 s on
  hover or focus, back in about 0.9 s.
- **First look**: each touchable demo gives one small nudge the first
  time it is 70% in view (`useFirstLook`), once per visit, and none once
  you have touched it or under reduced motion, where its porch button and
  note are the cue.
- **Scripted demos** loop only while visible (`useVisible`) and pause
  when hidden; timers live in one place and are cleared on pause.
- **Spinners**: CSS `.spin` (0.9 s in 12 steps, a spoke every 75 ms as
  the app's) for the working mark's twelve spokes, `Braille` (80 ms, shared
  ticker) for text spinners, inside `<Live>`.

### Reduced motion

`prefers-reduced-motion: reduce` keeps the page alive but still: entrances
become 400 ms fades, spinners slow to 2.4 s, halos stop, marquees run at a
third, the silk and the section light hold one still frame, scripted
demos swap states with 200 ms crossfades instead of movement, drags still
work but release without bounce.

### Performance budget

- Animate only transform and opacity (plus color on hover).
- No rAF or interval runs at rest. A scripted demo may run while it is
  on screen; everything else must be still. Check: scroll so only your
  non-scripted parts are on screen (or hide the tab), wait 6 s, then count
  `requestAnimationFrame` calls over 2 s: it must be 0. The foundation
  alone measured 0 at the top of the page. Script to copy:
  `/tmp/claude-1000/-home-xevrion/2cae7f1a-fdfc-4e2d-a0f6-bc30cc306e0d/scratchpad/design-team/brand/shoot.mjs`.
- DPR capped at 2 for 2D canvases. WebGL only for the hero's silk and the
  section light, sized in CSS pixels times a fraction (never times the
  DPR), under a pixel cap, at a capped frame rate, and stopped off screen,
  in a hidden tab and under reduced motion (see Section light).
- No layout shift: tabular numbers, fixed heights for changing rows.

## The background

There is no background component. The night wall that once sat behind
everything (lit panes, pointer lamplight, click rings, `lib/wall.ts`
events) went with the move to black and white in Geist; the body paints
`bg-background`, pure black or white, and colour comes only from the
section light below. Nothing calls `wall()` any more, so the demos below
that mention it now only do their own part.

## The frame

- Rails: 1 px `--rule`, full height of `main`, fading in over the first
  240 px.
- Each `Section` opens with a full-width 1 px rule; at each rail a
  `LitMark` (9 px) sits on the crossing. The section in the middle of the
  viewport is "active": its marks light (220 ms) and its label name turns
  chalk; the nav shows `~/name`.
- Label row: 48 px tall, `t-label`: index in smoke, name in ash/chalk,
  section key on the right as keycaps.

## Nav

`components/site-nav.tsx` (foundation-owned). A sticky 56 px slot that
never changes size, so nothing under it moves. At the top it is a bar with
no background on the page's column: wordmark (links to top), the section
links, GitHub, light or dark, **Download**. After 24 px of scroll it
gathers on one spring (bounce 0.18, 0.55 s) into a centred pill 860 px wide
(the screen less 12 px a side when narrower), 48 px tall, 12 px from the
top: frosted glass (background 80%, popover 80% in the dark,
`backdrop-blur-2xl`, `saturate(1.5)`, a 1 px `rule-hi` rim, a soft shadow;
on touch screens 92% with no blur, since it sits over the moving hero), and
spreads back out at the top. Every control is 32 px (44 px to a finger). A
lamplight pill at 8-10% sits behind the link of the section in view
(`aria-current`), slides between links on a spring and previews the link
under the pointer; none in the hero. GitHub shows the star count in mono
once GitHub says, nothing until then. Download is the visitor's system
("Download for macOS" from lg, "Download" below; Linux opens its formats;
the install section before the browser says and on phones). Under 768 px
the pill holds the wordmark, Download and a menu button whose sheet has the
links, GitHub and the theme; it closes on a link, outside, esc or the
button, and keeps Tab inside. Reduced motion: every change is instant.

## Sections

Order and numbers live in `lib/sections.ts`. Copy below is final unless
marked "may improve"; keep it true.

### Section light (`components/ui/glow.tsx`, `lib/glows.ts`)

- Every section has a colour of its own: the hero's silk field, rolled
  from a random seed with the god-shaders kit and kept when its critic
  passed it. The seeds walk round the colour wheel down the page.
- It pools behind the band's drawing (`Band glow`), faded out well before the edges, and
  shows through the hatch lines of the section's stripes (screen-blended
  in the dark, multiplied in the light, so the grey hatch stays).
- Cost: one shared WebGL context draws them into their own 2D canvases,
  at 0.5 of their CSS size (not times the DPR), under a cap of 300k drawn
  pixels a glow (150k on a phone, a tablet or a machine with 4 cores or
  4 GB or less, `lowPower` in `lib/gpu.ts`). Every glow is a still frame,
  drawn once, except the one in the section being read (`liveIn`), which
  moves at 24 fps (20 on those weaker devices); the stripes never move.
  Nothing draws off screen or in a hidden tab, and reduced motion holds
  every frame still.
- The hero's silk is its own WebGL canvas at 0.6 of its CSS size, 30 fps,
  under a cap of 520k pixels (220k on weaker devices). The colour along
  the palette is a 256-step texture worked out once, and the fade at its
  bottom is drawn in the shader, not a CSS mask.
- Both back off on a machine that can't keep up (`Budget` in
  `lib/gpu.ts`). Each notes how long the frames it draws in take, against
  the screen's own rate, measured first from the page's frames (60 a
  second, or 30 on a 30 Hz screen, a laptop saving its battery or a phone
  in low power mode, which isn't a slow machine): from its first frames,
  then every half second, it cuts its pixels by how far behind they are,
  down to a floor (90k for the silk, 60k a glow), and if still behind there
  draws half as often. It never climbs back.
- Frame rates hold on any screen (`Pacer`): a frame is due a whole frame
  after the last one's time, not after the refresh it drew on, so 24 fps
  at 60 Hz draws every second and third refresh, not every second (30).
  Between frames each sleeps on a timer. The glows' shared context waits
  for an idle moment and links its shader in the background where the
  browser can, so a glow coming on screen doesn't hold up the page.

### Contrast

- Every text passes 4.5:1 (3:1 at 24 px and up) in both themes, over the
  glows too: smoke is oklch 0.5 light / 0.63 dark, ash (muted-foreground)
  0.48 light. Dimmed things (an idle scene, a sleeping row) dim to 0.9
  with grayscale, not to a third.

### Hero (`sections/hero.tsx`, package A)

- **Layout (lg+)**: eyebrow, then the H1 over 3 lines across the left
  ~8/12 of the column; to its right, aligned to the H1's last baseline, a
  vertical **legend of the four status marks** (`StatusMark` md + label:
  "working", "waiting on you", "running", "asleep") in `t-label`, which
  teaches the alphabet the rest of the page uses. Under the H1: lede on
  the left, install command on the right (as the stub). Then the live
  window, the full width of the content column, all four corners in view
  (container overflow visible, page overflow clipped by body).
- **Eyebrow**: `LitMark lit` + `free and open source · for Claude code
  and Codex` (`t-label`, ash). Not a pill.
- **H1**: `Every coding agent, one window. / Close it, they come back` +
  `PorchDot` (delay 1100). `RiseLines now`.
- **Lede**: "Kennel runs Claude Code, Codex and any other agent CLI in native
  tabs, and brings every session back after a quit, a crash or a reboot."
- **Laptop heights (lg+)**: the space above the H1, above the buttons and
  above the window follows the screen's height (`svh` clamps in
  `sections/hero.tsx`), so at 1280 x 800 the H1 starts 56 px under the nav
  and the window's top third is on the first screen; from about 1100 px
  tall it has the full room.
- **Announcement**: above the H1, a quiet pill (`bg-foreground/[0.07]`,
  32 px, 44 under a finger): a porch dot, "Kennel 0.1.0 is out", a
  hairline, "Release notes" and an arrow, to the release on GitHub. Its
  words and link are `ANNOUNCEMENT` in `lib/release.ts`.
- **Download** (`download/download.tsx`): the primary pill says
  "Download for macOS", "for Windows" or "for Linux", from the browser's
  user agent, and downloads that system's file from
  `releases/latest/download/` (names from `release.yml` and
  `release.sh`, in `lib/release.ts`); on Linux it opens a small menu of
  .tar.xz, .AppImage, .deb and .rpm (Base UI `Menu`). The server renders "Download
  Kennel" to `#install` and two empty round slots, and the pill keeps one
  width (15.5 rem), so nothing moves when the browser fills them in. Two
  round 44 px buttons beside it, with the other two systems' marks
  (`ui/os-marks.tsx`), then the GitHub pill with its stars. Under them
  the install line (copy pill) for the visitor's system, and "Or paste
  that in a terminal. Free and MIT licensed."
- **Proof** (`hero/proof.tsx`): under the window, six dashed cells
  (2 x 3 on phones, 3 x 2 on tablets): MIT, Rust, 23 MB, ~160 MB, ~1 s,
  0 connections, each in `t-data` with one `t-small` line, and a footnote
  with the day they were measured (the README's "Numbers") and the star
  count once GitHub says. No logos, no users.
- **The window** (`window-demo.tsx`, `hero/parts.tsx`): an `AppWindow`
  drawn as the app is now (desktop/src/ui), in its own theme: Kennel in
  the dark, kennel light in the light (`--app-*` in `globals.css`, worked
  out from `palettes.rs` by `theme.rs`'s derive), set in the system's font
  (`font-app`), terminal in the mono. The window is the chrome's plane;
  the pane is an `Island` on it with a 6 px gutter and 10 px corners.
  Sidebar (284 px): header with the wordmark, the count that leads with
  what most wants you (it opens the usage popover), the inbox only while
  something in it is new (amber while a tab waits), + and hide sidebar;
  one-line rows (the app's compact setting; it starts with two) 36 px
  tall with 14 px names and the agent's logo before the name on every
  row, a mark only for working (spinner) and waiting (amber ring, and an
  amber "Waiting" pill at the row's end, no wash), the blue done dot in
  the status slot for a finished turn you haven't seen, a quiet name for
  asleep, and at the end the timer (from a minute); folder rows 32 px with
  the chevron in the status slot; at the foot the usage meter (a line per
  agent: logo, name, "5h 42%  Week 61%"), then the "Jump to a tab" field
  and two icons. Pane header: the logo, the "folder / tab" trail, the
  path, the state when it says something, and sleep and more. A sleeping
  tab's pane shows its last screen dimmed, over a bar with "Asleep", Wake
  and Close Tab. Overlays
  (the picker, the usage popover, toasts, the asleep card) are layers
  (`LAYER`): the overlay plane, a firm edge and a shadow, over one dim.
  The working tab opens mid-session (its first lines already on screen,
  the rest streaming in: tool calls, their output and a tinted diff), so
  the pane reads like a real one, not an empty terminal.
  Icons are Lucide at Kennel's 1.75 stroke (`ui/app-icons.tsx`), keys
  in the app's one-chip keycap (`AppKeys`).
  - **Scroll-linked settle (lg+ only, not under reduced motion)**: over
    the first 280 px of scroll, the window lifts from `translateY(40px)`
    to rest (whole pixels, ease-out over the scroll, `transform: none` at
    rest; no scale, which painted the window's 1 px lines and text
    soft), and the sidebar's
    rows slide in 8 px from the left with 40 ms stagger. `useScroll` +
    `useTransform` from `motion/react`, applied as `transform` strings.
  - **Self-playing session (about 15 s loop, only while visible)**: the
    working tab's terminal streams lines (one per 150-350 ms); another
    finishes and turns **waiting**; a soft fake pointer glides to it and
    clicks; you answer (`1`, enter) and it works again; the pointer wakes
    a sleeping tab into its exact session (`claude --resume <id>`), and
    the tab you left finishes with the blue done dot on its row. Then two
    toasts stack ("Copied Claude's last answer, 12 lines", "Slept 1 idle
    tab." with Wake It), alt+g brings up the picker over the dimmed window
    and types "auth", and alt+l opens the usage popover, rising from the
    meter (a section per account with its plan, one line per limit: name,
    bar grey until 80%, %, reset; Refresh and Last 7 Days at its foot). Loop.
  - **Hands on**: hovering or focusing a sidebar row stops the script
    (eases out the pointer) and shows that tab; clicking a sleeping tab
    wakes it; `alt+g` on the page opens the picker in the window if the
    hero is on screen (bringing the window up at once when it only peeks
    in under the fold), otherwise jumps to Sessions; the header's count
    opens and closes the usage popover. The script resumes 4 s after the
    last interaction.
  - Under the window, `t-small` smoke: "A live copy of the app, not a
    video. Click a sleeping tab to wake it. This page knows Kennel's keys
    too: try alt+/" with keycaps.
  - Phone (below 640 px): the sidebar (no footer, fewer header icons,
    44 px rows) over a fixed 248 px pane, terminal at 12 px, so a woken tab's
    `claude --resume` line shows; no fake pointer on touch, "Tap" in the
    hint; the loop skips the picker. On touch the install command gives
    way to `Handoff` ("Kennel runs on your computer": share or copy the
    link, star on GitHub).
- **Reduced motion**: no settle, no fake pointer; states change every 3 s
  with 200 ms crossfades.

### 01 Any agent CLI (`sections/agents.tsx`, package C)

- One short line under the label, then a full-bleed `Marquee` (26 px/s)
  of CLI chips: `claude`, `codex` with `AgentGlyph`, then opencode,
  gemini, aider, cursor, copilot, qwen, pi, crush, and shells bash, zsh,
  fish with the shell glyph, ending with a dashed "any other cli" chip.
- Chips: 36 px tall, radius 6, graphite, ring `--rule`, `t-label` ash.
  Hover a chip: chalk text, ring `--rule-hi` (150 ms). The marquee eases
  to a stop under the pointer.
- Copy: "**Each tab runs the real CLI, exactly as it ships.** Claude Code
  and Codex resume by their exact session id; the rest start in the right
  folder."

### 02 Sessions (`sections/sessions.tsx`, package A)

- **Heading**: `Every session / you ever ran.` Lede: "**One key lists
  every Claude and Codex session on your disk**, started in any terminal
  on any date. Search what you said and what the agent answered, and it
  opens in a tab, in the right folder, resumed by its exact id."
- **The session wall** (rebuild of `session-wall.tsx`): 7-8 full-bleed
  rows of session titles (`font-term` 14 px, ash at 55%, `~/project` in
  smoke) each a `Marquee` at 14-30 px/s, alternating direction, with
  agent glyphs between titles. Centred over it, a search field (pane,
  radius 12, 52 px, `field` class for focus, `id="session-search"`,
  placeholder "search every session: try auth, twice or tray", keycaps
  `alt g` on the right) and a result line under it ("60 sessions from
  every project, from any terminal, any date").
- **Typing**: every row eases to a stop (that's the Marquee's focus
  behaviour); matching titles turn chalk and get a lamplight underline
  (1.5 px, scaleX 0 to 1, 220 ms), the rest fade to 18% (200 ms). Up/down
  moves a highlight through matches; enter "opens" one: a small row slides
  under the field (180 ms) "opened in a tab · `claude --resume 0f4f834e`"
  with the working mark. Escape clears.
- Edge masks 72 px both sides; the wall's top and bottom fade into night
  over 64 px.
- Phone: 5 rows, field full width, no keycaps.

### 03 Restarts (`sections/restart.tsx`, package B)

- **Heading**: `Pull the plug. / Keep every session.` Lede: "Quit it,
  reboot or crash. Every tab comes back, and Claude and Codex resume their
  exact session. A turn that was running stops; a Claude tab says so,
  and Kennel usually offers to continue it."
- **Drawing** (rebuild of `plug-demo.tsx`): a compact `AppWindow`
  (sidebar of 6 tabs + footer "3 awake · ... MB") with its power cord
  hanging from the window's bottom edge to a plug in a wall socket under
  its right edge (drawn in profile in `components/restart/art.tsx`; the
  cord is three strokes, a ring, a core and a sheen, hanging through a
  spring-driven belly). The status line sits under the window, level
  with the plug.
  - **Drag the plug** (pointer capture, 1:1 with the grab offset). While
    the prongs are in, it pulls out stiffly and barely moves sideways; it
    unplugs the moment they leave. Out of the wall it follows the pointer
    within the cord's reach, which gives a little rather than stopping
    hard; near the socket and lined up, it pushes itself in with a click.
  - **Unplugged**: the screen folds to a line of lamplight and goes out
    (460 ms); the label row reads "power off". Plugged back, the line opens
    back into the picture (620 ms).
  - **Plugged back** (drag, or the pane button "plug it back in"): boot.
    Window fades up (220 ms), every tab appears asleep (hollow rings),
    then the active tab wakes: its row lights, the pane prints `$ Claude
    --resume 0f4f834e-19a3-4c2e-…` one character per 12 ms, status
    working, then the same last lines it had. A `t-label` under the
    window shows "session 0f4f834e · resumed" with a lit mark.
  - "drag me" (`Callout`) under the plug until the demo is touched; on
    first view the plug tugs 6 px out of its socket and clicks home.
  - Button row under the drawing: porch button "pull the plug" (keycap
    `p` while the section is active), and a smoke hint "or drag the plug
    out of the wall, and back".
- **Reduced motion**: no drag physics (click toggles), crossfades only.

### 04 Sleep (`sections/sleep.tsx`, package B)

- **Heading**: `Sixteen tabs. / Three lights on.` Lede: "**Keep a tab for
  every project.** One you aren't using can stop its process and give
  its memory back, then wake into the same session when you press
  enter." / "Idle tabs can go to sleep on their own after 15 minutes, an
  hour or four. Kennel never puts one to sleep while its agent works,
  waits on you or runs a build."
- **Drawing** (`sleep/lights.tsx`, a band like the others): the Kennel at
  night as an isometric line drawing, a house on a slab under a moon with
  sixteen windows on its gable front, one per tab. Lit: white, with a
  soft glow in dark mode, and the tab's mark (prompt, spinner, the
  waiting ring with a pulsing frame). Asleep: dark, with the window's
  cross. A meter on the side wall counts the MB still in use; the status
  row says `11 awake · 2,676 MB`, or the tab under the pointer. "example
  figures, not a measurement" under the drawing.
  - alt+shift+z (here and via `kennel:sleep` from page-keys) puts every
    idle tab to sleep, one light after another (140 ms apart, 900 ms
    sleep curve), a z drifting up from each; again wakes them (50 ms).
    Working and waiting tabs stay lit.
  - Clicking a window wakes or sleeps that tab; one working or waiting
    says it stays up. Arrow keys move between windows.
  - Plays by itself (out, then on again) while on screen until touched.
- **Reduced motion**: lights crossfade, no stagger travel.

### 05 Needs you (`sections/needs-you.tsx`, package B)

- **Heading**: `Know which one / needs you.` Lede: "Claude and Codex
  tabs show when they're working, done or waiting on you." Notes:
  "Never read off the screen" (Claude and Codex report it themselves;
  other agents get it from their bell and their output, one that asks
  without a bell shows as finished, tried with a stand-in agent so far;
  no hooks), "What it asks" and "Everything that happened" (`alt+i`).
- **Drawing** (`needs/mailboxes.tsx`, a band): every tab a round-topped
  mailbox on a post, in a row on a slab, its name on top and its mark on
  the door (spinner, done dot, waiting ring). Waiting tabs have their
  flag up (spring). While on screen, working tabs finish one at a time
  (every 2.6 s, from a script of what each says).
  - alt+u (here and via `kennel:needs` from page-keys) opens the one that
    has waited longest, else the oldest finished: the door drops, a
    letter rises over the box, the status row names it and its question
    takes the hint's place; 2.6 s later it's answered and goes back to
    work. Clicking a mailbox opens that one.
  - Until touched it answers by itself when three need you.
- **Reduced motion**: no travel; flags and doors jump, the letter fades.

### 06 Why Kennel (`sections/why.tsx`, package C)

- **Heading**: `Built around the sessions / you already have.`
- **Body**: a ledger, not cards: one `.panel` with two columns, "Kennel
  does" and "Kennel doesn't", rows split by 1 px rules. "does" rows start
  with a lit mark (lamplight dot), "doesn't" rows with an asleep ring.
  - does: start from the sessions you have; run the real CLI, untouched;
    resume each tab by its exact session id; put idle tabs to sleep and
    give the memory back; run native and offline (Rust, drawn on the GPU,
    no browser inside).
  - doesn't: install hooks or plugins in your agents; edit `~/.claude` or
    `~/.codex`, or read your login; need an account; open network
    connections of its own; add a chat window, task board or agent of its
    own.
  - Each row: `t-title` 16 px chalk + one `t-small` line (reuse the old
    DIFFERENT texts).
- Phone: the two columns stack.
- No competitor names, no "vs" table with other products.

### 07 Side by side (`sections/side-by-side.tsx`, `side/*`)

- A band built like Small things: `Many agents, / side by side.`, its lede
  and seven names on the left, the one picked drawn large on the right,
  taking turns (6.5 s) while on screen. Every one is in testing and says
  so under its drawing.
- The drawings (`side/art.tsx`) are pieces of the app as it is now, in
  its theme and sizes, drawn at 560 x 340 and scaled down (never up) to
  fit: split view (the third pane drops in where its outline showed),
  the workspaces palette, a race's compare view (lanes finish one by one
  and one is kept), peek's card over the pane, the mini window over
  another app, two-line rows with a port and change counts, and the usage
  popover with two accounts and the offer to continue on the one with
  room. Each plays its moment once when it takes its turn (`side.css`:
  transform and opacity only, the last frame at rest, nothing under
  reduced motion).

### 08 Small things (`sections/details.tsx`, `details/tiles.tsx`)

- A band: the heading `The small things, / done for you.`, its lede and
  the eight as a list on the left; the one picked, drawn large, on the
  right. They take turns (6.5 s, a bar filling under the name) while on
  screen; hovering a name shows it, clicking one stops the turns.
- Each is a drawing of its own in Kennel's real palette (kennel dark /
  kennel light, following the page's theme), with real thickness and one
  live moment (`details/art/*`, `details/themes.tsx`): the limits panel's
  cells rising to 42% and 18%; a tab at night turning 02:00 as continue
  types itself; a queued message dropping in when the turn ends; a
  worktree rising off main with its own branch; two folders with their
  own badges, the work one's environment lifting out; the window fading
  while its agents work on and the tray pings; a click on
  src/main.rs:42 arcing to the editor; and the 33 themes stood on edge
  with a swell that follows the pointer.

### 09 Numbers (`sections/numbers.tsx`)

- Four stats in dashed cells across the rails (2 x 2 on phones): `~1 s`
  "to the first window", `160 MB` "for Kennel and five shell tabs", `0` "hooks
  in your agents", `~1 %` "of one core when idle" (the two "~1" never
  touch). Each cell has a small isometric drawing over its number: the
  window off its footprint, a memory stick, an agent's block with a
  dashed hook that isn't there, a processor with one core barely lit.
- The digits roll in once like an odometer. Footnote in its own dashed
  row: "Measured on one laptop with five shell tabs. How, and how to
  check it yourself."

### 10 Install (`sections/install.tsx`)

- A band: `Bring your / agents home.`, the lede "Free and MIT licensed.
  Needs Claude or Codex on your PATH.", `Handoff` under a finger, and a
  note linking the README.
- Beside it (`install/homecoming.tsx`): the Kennel as a doghouse with its
  door open, and Claude, Codex, Gemini and a shell queued up the dashed
  path, hopping one slot nearer every 1.5 s until the front one goes in
  (on screen only; still in line with reduced motion), the band's light
  pooled behind it.
- Under the drawing (`Band foot`, `install-tabs.tsx`), no box: dashed
  rows edge to edge like the numbers. The systems as three cells (lit
  mark where ready, asleep ring in testing), the system's command (curl
  on Linux and macOS, irm in PowerShell on Windows) on its own line
  with a tonal copy pill, then three cells of what the installer
  promises (SHA-256, your user and no sudo, packages on the releases
  page). macOS and Windows say where they are instead; the panels share
  one grid cell so switching never changes the height.

### 11 Questions (`sections/faq.tsx`)

- A band: `Fair questions.` and "Something else? Ask on GitHub." on the
  left, the `<details>` list on the right between dashed rules (the rule
  sits outside each details, which hides everything but its summary while
  closed). Plus turns into a cross; the answer fades up 4 px.

### 12 Get Kennel (`sections/get-kennel.tsx`)

- The last word, centred: "Every agent, back where you left it" with the
  page's second porch dot, one lede line, and the download row with
  "Star on GitHub" and its count (`Handoff` under a finger). A faint
  foreground pool rises from its bottom edge into the footer.

### Footer (`sections/footer.tsx`)

- Between the rails, which run on to the page's bottom, in the numbers'
  language: four dashed link cells (GitHub, Guide, Changelog, Issues),
  each a big name with an up-right arrow that nudges on hover and what
  it is under it, 2 x 2 on phones. Then one quiet row (logo and "Every
  coding agent you run, in one window." on the left, Install, Uninstall
  (the README's install section, which ends with it), Privacy and MIT
  license on the right) and the trademark line. No list of the page's
  sections (the nav is one) and no systems list (install says it).
- Under it, "kennel" as wide as the rails, filled with a faint floor and
  the footer's seeded light running inside the letters: a
  background-coloured layer with the word in the foreground colour,
  multiplied in the dark and screened in the light, so outside the
  letters is exactly the page. No outline, since a stroke traces the
  font's overlapping contours. It stands on the bottom edge with its feet
  cut.

### Page keys (`components/page-keys.tsx`, package A)

- `alt+/` opens the key sheet: centred `.panel` 520 px, list rows with
  label (Funnel Sans 14) and keycaps, the ones that work on the page in
  chalk with a lamplight "works here" note, the rest in smoke. Opens with
  opacity + scale 0.97 to 1 (180 ms ease-ui), no bounce; closes faster
  (140 ms). Esc closes; focus moves into it and back.
- Keys on the page: `alt+g` (sessions search), `alt+u` (needs you,
  triggers its jump), `alt+shift+z` (sleep demo), `alt+/` (the sheet),
  `d` (install, owned by the nav button). Keyboard actions are instant
  scrolls (`behavior: "auto"` under reduced motion).

## Package split

| Package | Owns | Heavy pieces |
| --- | --- | --- |
| A | `sections/hero.tsx`, `sections/sessions.tsx`, `components/page-keys.tsx`, `components/window-demo.tsx`, `components/session-wall.tsx`, new files under `components/hero/` and `components/sessions/` | live window + scripted session, session wall search |
| B | `sections/restart.tsx`, `sections/sleep.tsx`, `sections/needs-you.tsx`, `components/plug-demo.tsx`, `components/night-demo.tsx`, `components/toast-stack.tsx`, new files under `components/restart/`, `components/sleep/`, `components/needs/` | drag-the-plug, Kennel at night, notification stack |
| C | `sections/agents.tsx`, `sections/why.tsx`, `sections/details.tsx`, `sections/numbers.tsx`, `sections/install.tsx`, `sections/faq.tsx`, `sections/footer.tsx`, `components/install-tabs.tsx`, `components/copy-command.tsx` (delete), `components/theme-picker.tsx` (delete), new files under `components/agents/`, `components/details/`, `components/numbers/`, `components/install/`, `components/footer/` | odometer, tiles, carved footer |
| foundation | `app/*`, `components/ui/*`, `components/site-nav.tsx`, `lib/sections.ts`, `lib/gpu.ts`, `lib/use-*.ts`, `lib/ticker.ts`, `lib/active-section.ts`, BRAND.md, DESIGN.md | |

Nobody edits another package's files or the foundation's. Need a CSS
keyframe? Use a stylesheet next to your component, or Tailwind arbitrary
values, not `globals.css`. The sections use plain stylesheets with a short
prefix per component (`kw-` window, `ks-` sessions, `plug-`, `house-`,
`needs-`, `kt-` tiles, `ko-` odometer, `kc-` carved wordmark, `kk-` keys)
imported for their side effect. CSS modules (`*.module.css`) work too:
`next.config.ts` runs Tailwind only on plain stylesheets.

`.panel`, `.window` and the type classes (`.t-*`) sit in the components
layer, and the `h1`-`h3` / `p` wrapping rules in the base layer, so a
utility on the same element (`rounded-*`, `bg-*`, `text-smoke`,
`text-[16px]`, `text-balance`) changes that one property. No `!` needed.

## Done means

- `bun run build` passes; no console errors or React warnings in dev.
- 1440 and 390 screenshots of your sections look right next to the
  foundation's (same rails, labels, type, colors). No horizontal scroll
  at 390.
- Every interactive thing works with the keyboard and shows the one
  focus ring.
- Reduced motion checked (`page.emulateMedia({ reducedMotion: "reduce" })`).
- Idle check: no rAF or interval running at rest with your section on
  screen after its demo settles or pauses (scripted demos may loop while
  visible, but must stop when off screen or the tab is hidden).
- Copy: true, short, no rival names, no arrow glyphs, keys as keycaps.
