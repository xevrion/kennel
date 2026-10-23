# kennel.dev design spec

The flagship page of the kennel brand. BRAND.md says what the brand is and
why; this file says exactly how the page is built. When the two disagree,
fix whichever is wrong; don't improvise a third answer.

## Art direction in one paragraph

A quiet house at night. The page is graphite night, ruled like a sheet,
with a wall of sleeping panes behind it. Lights come on where you are:
the wall lights at the edge you scroll into, the pointer carries
lamplight, a click sends a porchlight ring. Big, soft, tight Funnel
Display headlines; plain Funnel Sans; Martian Mono for anything a machine
would say. Each section is a tab of kennel, labelled like one, and each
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
| background | `components/background/night-wall.tsx`, API in `lib/wall.ts` |
| nav | `components/site-nav.tsx` |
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
| `StatusMark` | working / waiting / running / asleep at sm 10, md 12, lg 16, xl 22; `halo` on waiting; `tone="page"` outside app drawings (running turns lamplight) |
| `Braille` | the braille spinner from the shared ticker, `active` from `useVisible` |
| `AgentGlyph` | claude / codex / shell glyphs |
| `AppWindow` | the frame every app drawing lives in; `glow={{x,y}}` puts porchlight under it |
| `Marquee` | eases to a stop on hover/focus, back up on leave, runs only on screen, parks on a whole device pixel so its items' 1 px edges stay sharp; `held` stops it from outside with the same glide |
| `CopyCommand` | `$ command` + copy button with icon crossfade; `wrap` shows a long command whole, on as many lines as it needs |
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
| `--app-bg`, `--app-side`, `--app-fg`, `--app-muted`, `--app-line` | `app-*` | inside `AppWindow` only |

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
- **Spinners**: CSS `.spin` (0.9 s) for the arc, `Braille` (80 ms, shared
  ticker) for text spinners, inside `<Live>`.

### Reduced motion

`prefers-reduced-motion: reduce` keeps the page alive but still: entrances
become 400 ms fades, spinners slow to 2.4 s, halos stop, marquees run at a
third, the wall stops drifting and drops pointer light and rings, scripted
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
- DPR capped at 2 for canvases. No WebGL.
- No layout shift: tabular numbers, fixed heights for changing rows.

## The night wall (background)

`components/background/night-wall.tsx`, fixed behind everything
(`-z-10`). Body has no background on purpose (it would cover the wall).

| Layer | What |
| --- | --- |
| gutters | CSS pattern of 12 x 9 pane outlines, pitch 20 x 17, chalk 6%; masked to full in the side gutters, 14% behind the column; 40% everywhere under 900 px |
| hero | the same pattern at 4.5% across the whole width, masked to the top 30-72% of the viewport, fading out over the first 0.8 viewport of scroll |
| canvas | lit panes only. Lamplight: fill 22% + stroke 30% of the light's brightness; porchlight: fill 70%. Weighted by the same gutter/hero mask. |
| grain | 180 px noise tile at 3.5% |

Behaviour: opening (34 lights come on around the hero over 1.6 s and go
out over 2-3 s, one of them porchlight); scroll (up to 9 lights per
scroll event at the entering edge, 2% porchlight, hold 0.3-1.8 s, sleep
1.5-2.4 s); pointer (1-2 lights within 64 px every 45 ms, mouse only);
click (a porchlight ring at 0.8 px/ms, 22 px band, each pane lit for
0.3-0.5 s so the ring leaves a short trail, thinning out by 800 px); `lib/wall.ts` events (`wake`, `burst`, `sleep`, which puts every
light out in 0.5 s and holds the wall dark for 2.6 s). Parallax 0.35.
Lean (fine pointers only, not under reduced motion): the wall leans away
from the pointer, up to 6 px across and 4 px down at the screen's edges,
on a critically damped spring (about 0.85 s to settle, solved exactly per
frame); the canvas of lit panes leads by 0.08 s of the spring's speed (a
pixel or two) and lands back on the outlines. At rest both are snapped to
whole device pixels. The pattern layers bleed a pane past every edge and
the canvas 12 px, so neither drift nor lean shows an edge. Lights lit
from the pointer, a click or `lib/wall.ts` subtract the current lean, so
they land on the pane under the point. Loop stops when no light is on and
the lean has settled.

Sections should **use** the wall, not add another background: the sleep
demo calls `wall({type:"sleep"})` when it puts the kennel to bed, the
restart demo when the plug comes out, the needs-you demo
`wall({type:"wake", ...centerOf(card)})` when you jump to a waiting tab.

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

`components/site-nav.tsx` (foundation-owned). Sticky, 56 px, night at
72% with `backdrop-blur(16px) saturate(1.5)`, bottom rule appears after
8 px of scroll. Left: wordmark (links to top), then `~/section` in
`t-label` (from 375 px) that fades up 3 px on change. Right: section links
(lg and up, 14 px ash, chalk when active, with a lit dot under the active
one: on in 220 ms, out over 900 ms), GitHub (pane, sm and up),
**get kennel** (porch, keycap `d`, jumps to install). One porch button in
the nav; below it, each demo's one button is porch (`KeyButton`), and
everything else is pane or quiet.

## Sections

Order and numbers live in `lib/sections.ts`. Copy below is final unless
marked "may improve"; keep it true.

### Hero (`sections/hero.tsx`, package A)

- **Layout (lg+)**: eyebrow, then the H1 over 3 lines across the left
  ~8/12 of the column; to its right, aligned to the H1's last baseline, a
  vertical **legend of the four status marks** (`StatusMark` md + label:
  "working", "waiting on you", "running", "asleep") in `t-label`, which
  teaches the alphabet the rest of the page uses. Under the H1: lede on
  the left, install command on the right (as the stub). Then the live
  window, the full width of the content column, all four corners in view
  (container overflow visible, page overflow clipped by body).
- **Eyebrow**: `LitMark lit` + `free and open source · for claude code
  and codex` (`t-label`, ash). Not a pill.
- **H1**: `Your agents, / exactly where / you left them` + `PorchDot`
  (delay 1100). `RiseLines now`. Phone: same three lines, 48 px.
- **Lede**: "**kennel keeps every Claude Code and Codex session in one
  native window.** Close it, reboot or crash, and every tab comes back to
  its exact session. Nothing to import, nothing installed into your
  agents."
- **Install**: `CopyCommand` with the install line, then "Linux today.
  macOS and Windows are in testing." and a quiet `ButtonLink` "other ways
  to install" with `Arrow down` to `#install`.
- **The window** (rebuild of `window-demo.tsx` into the brand): an
  `AppWindow` styled like `docs/hero.png` (sidebar with folders api/site,
  tab rows: name, branch + path, MB, agent glyph; pane header "title path
  status MB"; terminal body in JetBrains Mono; footer rows "new tab alt n",
  "open a session alt g", "settings ctrl ,").
  - **Scroll-linked settle (lg+ only, not under reduced motion)**: over
    the first 280 px of scroll, the window lifts from `translateY(40px)`
    to rest (whole pixels, ease-out over the scroll, `transform: none` at
    rest; no scale, which painted the window's 1 px lines and text
    soft), and the sidebar's
    rows slide in 8 px from the left with 40 ms stagger. `useScroll` +
    `useTransform` from `motion/react`, applied as `transform` strings.
  - **Self-playing session (about 11 s loop, only while visible)**: the
    working tab's terminal streams lines (one per 150-350 ms); it
    finishes and turns **waiting** (porchlight ring, halo, and the window's
    `glow` moves under that row); a soft fake pointer (14 px ring, chalk
    40%, breathing scale 0.96-1.06 over 2.8 s) glides (ease-move, 600 ms)
    to it and clicks (ripple 0.4 to 1.4 over 460 ms); you answer (`1`
    typed in its prompt, enter) and it works again; then it wakes a
    sleeping tab into the same session (`claude --resume <id>` line appears, status working). An
    idle tab falls **asleep** (row dims to 60%, mark hollows, MB counts
    down to 0 in tabular figures). Then `alt+g` shows (keycaps light up)
    and a session picker slides over the pane (180 ms ease-ui, no
    bounce), types "auth" at 90 ms per letter, highlights a row, closes.
    Loop.
  - **Hands on**: hovering or focusing a sidebar row stops the script
    (eases out the pointer) and shows that tab; clicking a sleeping tab
    wakes it; `alt+g` on the page opens the picker in the window if the
    hero is on screen (bringing the window up at once when it only peeks
    in under the fold), otherwise jumps to Sessions. The script resumes 4 s
    after the last interaction.
  - Under the window, `t-small` smoke: "A live copy of the app, not a
    video. Click a sleeping tab to wake it. This page knows kennel's keys
    too: try alt+/" with keycaps.
  - Phone (below 520 px): the sidebar (no footer rows, no header icons)
    over a fixed 232 px pane, terminal at 12 px, so a woken tab's
    `claude --resume` line shows; no fake pointer on touch, "Tap" in the
    hint; the loop skips the picker. On touch the install command gives
    way to `Handoff` ("kennel runs on your computer": share or copy the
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

- **Heading**: `Pull the plug. / Lose nothing.` Lede (two paragraphs):
  "**kennel writes each tab's session id to disk the moment it changes**,
  so even a `kill -9` loses nothing." / "When it opens again every tab is
  there, asleep, and the one you were on picks up its exact session with
  `claude --resume`."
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
    (460 ms), then `wall({ type: "sleep" })` so the page's lights go out
    with it; the label row reads "power off". Plugged back, the line opens
    back into the picture (620 ms), then `wall({ type: "burst" })` from
    the window.
  - **Plugged back** (drag, or the pane button "plug it back in"): boot.
    Window fades up (220 ms), every tab appears asleep (hollow rings),
    then the active tab wakes: its row lights, the pane prints `$ claude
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
  hour or four. kennel never puts one to sleep while its agent works,
  waits on you or runs a build."
- **Drawing** (rebuild of `night-demo.tsx`): **the kennel at night**, the
  brand's house: a pitched roof (1.5 px, chalk 25%) and two walls standing
  on the ground (1.5 px, chalk 14%) around a 4 x
  4 grid of pane windows (4 : 3, radius 1/6 h), each a tab with its name
  in `t-label` under it on hover/focus. Lit windows: lamplight fill 85%
  with a soft lamplight bloom (box-shadow 0 0 24px lamp/25%); one waiting
  window: porchlight ring-around-dot drawn in the pane, plus the drawing's
  `porch-glow`; asleep: night fill with a soot outline. No amber-brown
  fills: brightness is lamplight, amber only means waiting.
  - Readout under the house in `t-data` 32 px: `3 awake` and memory in
    MB that counts down (tabular). Memory numbers in the drawing are
    illustrative per-tab figures; don't present a total as measured. A
    smoke footnote under it says so: "example figures, not a measurement".
  - "click a window" / "tap a window" (`Callout`) from above the eaves
    to the top right window until the house is touched; on first view
    that dark window flickers on and goes out (1.5 s, once).
  - Porch button with keycaps `alt shift z`: "put idle tabs to sleep".
    Idle windows go out one by one (70 ms stagger, 900 ms sleep curve),
    the working and waiting ones stay lit (a smoke note says why:
    "never while its agent works or waits on you"), and
    `wall({ type: "sleep" })` darkens the page's wall too. Pressing it
    again wakes them (wake curve, 40 ms stagger).
  - Clicking a dark window wakes just that tab (220 ms) and shows
    "resumed · same session" under it for 1.6 s.
  - `alt+shift+z` on the page (page-keys) triggers the same thing via
    the `kennel:sleep` window event the old demo listens for; keep it.
- **Reduced motion**: lights crossfade, no stagger travel.

### 05 Needs you (`sections/needs-you.tsx`, package B)

- **Heading**: `Know which one / needs you.` Lede: "**Claude and Codex
  report when they start, finish or need an answer**, and kennel shows it
  on every tab. No guessing from the screen, no hooks." / "`alt+u` jumps
  to the tab that has waited on you longest. A notification and the tray
  tell you when one needs you, and the inbox keeps what you missed."
- **Drawing** (rebuild of `toast-stack.tsx`): a stack of kennel
  notifications (graphite pane cards, radius 12, ring `--rule`: status
  mark, tab name in Funnel Sans 500 14 px, one line of what the agent
  said in ash, time in `t-label` smoke). New ones drop in from above
  every 2.4 s while on screen (`@starting-style`, 420 ms ease-ui,
  max 4 visible, the rest compress behind at scale 0.95/0.9 and 14 px
  steps). Hover the stack: it fans out (y = i x 82 px, 300 ms ease-ui).
  Next to it, a slim sidebar strip of 5 tab rows (`AppWindow` without a
  header) whose marks match the cards.
  - With a mouse, "hover me" (`Callout`) above the stack until it is first
    fanned; on first view the folded cards part from 14 to 24 px and
    close again (620 ms). Without a hover the stack is an open list.
  - Porch button "jump to the one waiting longest" with keycaps `alt u`:
    the oldest waiting card lifts and gets the porch ring halo, its row in
    the strip lights (2 px porchlight bar grows from h-0 to 40% over
    200 ms), and `wall({type:"wake", ...centerOf(row)})` sends a ring.
  - An inbox count chip ("inbox 3") in the strip's footer.
- **Reduced motion**: no drop-in travel, fades only; no fan-out movement,
  a crossfade to the open layout.

### 06 Why kennel (`sections/why.tsx`, package C)

- **Heading**: `Built around the sessions / you already have.`
- **Body**: a ledger, not cards: one `.panel` with two columns, "kennel
  does" and "kennel doesn't", rows split by 1 px rules. "does" rows start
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

### 07 Small things (`sections/details.tsx`, package C)

- **Heading**: `The small things, / done for you.`
- 8 tiles in a 4 x 2 grid from xl (2 x 4 from md to lg, where a quarter
  of the column is too narrow for the crops; 1 column on phone). Each tile:
  a 120 px tall crop of a tiny live UI built in HTML (inside a graphite
  pane with the app's colors), then `t-title` 16 px and one `t-small`
  line. The crops: a limits bar ("5h · 42% · resets 14:00", static); a
  "continue" being typed at 02:00 (types once on view); a queued message
  chip under a working row; a branch chip `main` and a worktree row; two
  folders with different env badges ("work", "personal"); a panel tray
  with kennel's icon and its real tray menu ("Close the window, not the
  work"); a terminal line with `src/main.rs:42` underlined on
  hover; a strip of 6 theme swatches (app themes, shown as small panes,
  inside the crop only).
- Keycaps (`alt l`, `alt a`) top-right of their tiles.
- Hover a tile: its crop's ring goes `--rule-hi` and its one live bit
  plays (150 ms). Nothing loops at rest.
- Copy: the old MORE list, with "31 themes: Every one checked for
  contrast, light and dark."

### 08 Numbers (`sections/numbers.tsx`, package C)

- Four stats in a ruled row (2 x 2 on phone): `~1 s` "to the first
  window", `160 MB` "for kennel and five tabs", `0` "hooks in your
  agents", `~1 %` "of one core when idle" (the two "~1" never touch).
  `t-data` at 44 → 76 px, unit at 0.36em smoke.
- On first view the digits roll in like an odometer (each digit its own
  column, translateY from 100% to its place, 600 ms wake, 60 ms stagger),
  once. Reduced motion: fade.
- Footnote: "Measured on one laptop with five shell tabs. How, and how to
  check it yourself." linking to the README numbers section.

### 09 Install (`sections/install.tsx`, package C)

- The only section with the porchlight mark (`waiting`), because this is
  the one waiting on you.
- **Heading** (centred): `Bring your agents home` + `PorchDot`. Lede:
  "Free and MIT licensed. You need claude or codex on your PATH for agent
  tabs."
- **Install box** (rebuild of `install-tabs.tsx` + delete the old
  `copy-command.tsx`): a `.panel` 640 px wide; a tab row "linux ·
  macos · windows" with a 2 px porchlight underline that slides between
  tabs (transform, 220 ms ease-ui); Linux shows `CopyCommand` with the
  install line and "Builds .deb, .rpm and a tarball are on the releases
  page" only if true (check `desktop/packaging` and the README; otherwise
  leave it out). macOS and Windows show an asleep mark and "In testing.
  Not released yet." plus a quiet link to follow progress on GitHub.
- Under it: a pane `ButtonLink` "read the guide" with `Arrow up-right`
  (not porch: the copy button's check is this screen's porchlight).

### 10 Questions (`sections/faq.tsx`, package C)

- **Heading**: `Fair questions.` (sticky on lg while the list scrolls).
- `<details>` list (animates height via `::details-content`), plus icon
  that turns into a cross (`rotate` 45°, 220 ms open, 160 ms close, 0.9
  while pressed; a color change under reduced motion); summary 17 px
  Funnel Sans 500 chalk with a faint fill on hover and press; answer
  `t-small` 15 px, fading up 4 px 75 ms after the open.
- Copy: the stub's five answers (the GPUI answer no longer names any
  other product; keep it that way).

### Footer (`sections/footer.tsx`, package C)

- Top row: `Wordmark` 22 + trademark line ("kennel is an independent
  project, not affiliated with Anthropic or OpenAI. Claude Code and Codex
  are their trademarks."), links (GitHub, Guide, Changelog, Privacy, MIT
  license) in `t-small`.
- **Status line** like a tab list, true today: `linux · ready` with a lit
  mark, `macos · in testing` and `windows · in testing` with asleep rings.
- **The carved wordmark**: "kennel" built from panes, full width at the
  bottom: each letter drawn on a pane grid (the wall's 12 x 9 panes at
  2x), outlines in soot, a handful of panes lit in lamplight, and the
  final porch dot as one porchlight pane. Hovering lights the panes under
  the pointer (CSS or a tiny canvas, transform/opacity only; idle at
  rest). It stands whole on the page's bottom edge (a half-hidden porch
  dot read as a mistake).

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
| B | `sections/restart.tsx`, `sections/sleep.tsx`, `sections/needs-you.tsx`, `components/plug-demo.tsx`, `components/night-demo.tsx`, `components/toast-stack.tsx`, new files under `components/restart/`, `components/sleep/`, `components/needs/` | drag-the-plug, kennel at night, notification stack |
| C | `sections/agents.tsx`, `sections/why.tsx`, `sections/details.tsx`, `sections/numbers.tsx`, `sections/install.tsx`, `sections/faq.tsx`, `sections/footer.tsx`, `components/install-tabs.tsx`, `components/copy-command.tsx` (delete), `components/theme-picker.tsx` (delete), new files under `components/agents/`, `components/details/`, `components/numbers/`, `components/install/`, `components/footer/` | odometer, tiles, carved footer |
| foundation | `app/*`, `components/ui/*`, `components/background/*`, `components/site-nav.tsx`, `lib/sections.ts`, `lib/wall.ts`, `lib/use-*.ts`, `lib/ticker.ts`, `lib/active-section.ts`, BRAND.md, DESIGN.md | |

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
