# Kennel brand

How Kennel looks, moves and talks. The website follows this now; the app
can adopt it later (the last section says how). Code that implements it:
`app/globals.css` (tokens), `components/ui/*` (pieces),
`components/background/night-wall.tsx` (the background).

## The idea: the light left on

Kennel is a home for your agents' sessions. Picture it at night: a house
with many windows. Most are dark, because those tabs are asleep and their
memory is given back. A few are lit, because an agent is working in them.
One has the porch light on, because that one is waiting on you.

Everything in the brand comes from that picture.

- **Night** is the ground: graphite, quiet, nearly black.
- **Lamplight** is work going on: a warm white, never a color.
- **Porchlight** is the one thing that needs you: amber, used for nothing
  else.
- **Panes** are the unit: the tabs in the sidebar and the windows of the
  house.
- **Sleep** is the rest state. When nothing happens, nothing moves. The
  page, like the app, stops drawing when you stop.

If a choice doesn't fit the picture, it isn't Kennel.

### Personality

| Kennel is | Kennel is not |
| --- | --- |
| quiet: one accent, lots of night | loud: glows, gradients, neon |
| warm: lamplight, rounded panes | cold: steel blue, hard chrome |
| exact: real session ids, measured numbers | vague: "blazing fast", "AI-powered" |
| made for the keyboard: keys on everything | mouse-only, hover-only |
| honest: "in testing" means in testing | promising what isn't shipped |
| at rest when idle | busy for the sake of it |

## Name

**Kennel**, with a capital K, in every sentence, title and label, also
mid-sentence: "Kennel is still running", "Quit Kennel". Never "KENNEL",
"Kennel app", "Kennel AI" or "the Kennel". It stays `kennel` where it is an
identifier: the binary `kennel-desktop`, paths, package names, URLs and env
vars. The wordmark beside the logo is lowercase **kennel** as styling, and so
are the small mono labels (below); that is lettering, not how the name is
spelled.

## Logo

The logo pairs a charcoal seated hound on a white porcelain tile
(`public/kennel.svg`) with **kennel** in Funnel Display 600 at -0.04em.

- **Proportions.** Word size = 0.72 x icon size; gap = 0.36 x icon size.
  Nav: 24 px icon, 17 px word. (`components/ui/wordmark.tsx`.)
- **Clear space.** A quarter of the icon's size on every side. Nothing
  else (no text, rule or edge) comes inside it.
- **Minimum size.** Icon 16 px on screen (use the pixel-fitted
  `kennel-16.svg` there). Below 20 px, show the icon alone.
- **Backgrounds.** Use the porcelain tile on both light and dark
  backgrounds. Its narrow rim keeps the edge visible on light surfaces.
- **Don't** recolor the icon or the word, set the word in another face,
  add a tagline lockup, outline it, put it on a photo, or make the word
  bigger than the icon is tall.

### The porch dot

Kennel's one typographic signature: the full stop of the hero headline
(and of the final call to action) is a real porchlight circle instead of a
period. It sits on the baseline at the size of a period and, once the line
has landed, sends its ring out twice and rests. (`<PorchDot />`.)

Use it **twice per page at most**: the first headline and the last. Never
in body text, never mid-sentence, never as a bullet.

## Color

Graphite night with one amber. Names are Kennel's own; use them in code
and in conversation.

| Name | Hex | Job | Contrast on night |
| --- | --- | --- | --- |
| **night** | `#0c0c0d` | the page; everything sits on it | — |
| **graphite** | `#141415` | panels of the page (cards, the install box) | — |
| **pane** | `#1c1c1e` | buttons, keycaps, chips | — |
| **pane-hi** | `#252528` | a pane under the pointer | — |
| **rule** | chalk at 8% | hairlines: rails, section rules, card rings | — |
| **rule-hi** | chalk at 14% | a stronger hairline: button rings, dashed "any other" | — |
| **chalk** | `#edece7` | headings, primary text | 16.5 : 1 |
| **ash** | `#a4a39d` | body text, secondary text | 7.7 : 1 |
| **smoke** | `#7f7e78` | labels, footnotes, the asleep mark | 4.8 : 1 (4.5 on graphite, 4.2 on pane: large text only there) |
| **soot** | `#3a3a37` | sleeping outlines, never text | 1.8 : 1 |
| **porchlight** | `#ffa21a` | waiting on you; the one action; focus | 9.7 : 1 |
| **porch-hi** | `#ffb648` | porchlight under the pointer | — |
| **ember** | `#c26a00` | the lip of a porchlight button | — |
| **lamplight** | `#f6f1e4` | working, lit, on | 17.3 : 1 |
| **pilot** | `#7ed9a0` | running (a solid dot), inside app drawings only | 11.5 : 1 |
| **flare** | `#ff6b5b` | errors, inside app drawings only | 7.0 : 1 |

Night on porchlight (text on a porchlight button) is 9.7 : 1.

### Rules

1. **Porchlight means "this one needs you", and nothing else.** On the
   page that is: the waiting mark, the one primary button (get kennel),
   each demo's one button (the thing to do in that drawing: "pull the
   plug", "put idle tabs to sleep", "jump to the one waiting longest"),
   the focus ring, the text selection, the copy check, the install
   section's mark, the porch dot, and the light it casts (`.porch-glow`)
   under something that waits. Never a decorative wash, gradient, border
   color, icon tint or hover color for things that don't need you.
2. **One porchlight action per screen**, besides the nav's get kennel
   and the focus ring: a demo's button, or the install section. A drawing
   may also show its waiting mark. If two actions on screen are
   porchlight, one of them is wrong.
3. **Lamplight is not white text.** It is the color of a lit pane and the
   working spinner. Text is chalk.
4. **Pilot and flare live inside drawings of the app**, where they mean
   what the app means. The page itself never uses green or red.
5. **No other hues.** No blue links, no purple, no lavender, no
   terminal-theme palettes on the page. (A drawing of the app may show one
   of the app's 33 themes inside its window frame, never outside it.)
6. **Text is chalk, ash or smoke.** Pick by importance, not by taste:
   headings chalk; reading text ash with its key phrase in chalk; labels
   and footnotes smoke.
7. Usage on a typical screen: about 70% night, 20% graphite and pane,
   9% text, under 1% porchlight.

### Daylight (for print and docs)

A paper variant for README images, slides and print, not for the site:
**paper** `#f2f0ea` ground, **graphite** `#141415` text (16.2 : 1),
**ember ink** `#a85400` in place of porchlight (4.7 : 1 on paper), panes
`#e6e3db`, rules graphite at 10%.

## Type

Three faces, each with one job, plus the app's own.

| Face | Job | Why it fits Kennel |
| --- | --- | --- |
| **Funnel Display** (500) | headlines, the wordmark | A grotesk with a soft, round build and a straight-tailed y: warm like a home, exact like a tool, and rare on developer sites, so it reads as ours. |
| **Funnel Sans** (400, 500) | everything you read | Funnel Display's text cut: same voice, built for 15-19 px. One family top to bottom keeps the page calm. |
| **Martian Mono** (300-500, width 87.5) | labels, keys, numbers, commands | A wide, square mono with real presence, narrowed a step so it sits beside Funnel. It is the "machine" voice: session ids, `alt+g`, `160 MB`. |
| **JetBrains Mono** | inside drawings of the app only | It is the app's terminal font. Using it there, and only there, keeps the drawings truthful. |

All are free (Google Fonts via `next/font/google`).

- Headlines are weight 500, never bold, set tight (-0.035em to -0.045em)
  with leading under 1. Body text is never tracked tighter than -0.006em.
- The small labels are **lowercase** Martian Mono, as styling, the way
  the wordmark is. Not uppercase, not wide-tracked.
- Every number that matters is Martian Mono with tabular figures.
- Keys are always keycaps (`<Keys keys="alt+g" />`), never plain text.
- Exact sizes are in DESIGN.md, "Type scale".

## Graphic language

### The pane

The unit of everything: a rounded rectangle at 4 : 3 with a corner of
about 1/6 of its height, taken from the icon (256 x 192, radius 30). The
background wall is made of 12 x 9 px panes; cards, windows and chips are
panes at other sizes. When you need a shape, use a pane before anything
else.

Corner radii, all multiples of 2 and concentric when nested:
**key 4, chip 6, control 8, card 12, window 14.**

### The status marks

The app's four marks are the brand's alphabet. They always mean the same
thing, on the page and in the app.

| Mark | Drawing | Color | Means |
| --- | --- | --- | --- |
| working | a turning arc (3/4 circle) | lamplight | the agent is busy |
| waiting | a ring around a dot | porchlight | it needs you |
| running | a solid dot | pilot (app) / lamplight (page) | a process runs |
| asleep | a hollow ring | smoke | stopped, memory given back |
| done | a filled 7 px dot | the app's done blue, inside app drawings only | a turn finished that you haven't seen |

The page adds one derived mark, **lit**: a hollow ring that fills into a
solid lamplight dot (`<LitMark />`). It marks "this one is on": the active
section on the frame, the eyebrow in the hero. Wake is 220 ms; going back
to sleep is 900 ms.

Use marks only with their meaning. A list of features is not a list of
working things; don't bullet it with spinners.

### The night wall (background system)

A wall of sleeping panes behind the page, like the windows of a house at
night. Lights come on where you are and go out on their own.

- Asleep panes are a 1 px outline at chalk 6%, brightest in the side
  gutters and faint (14%) behind the text column; over the hero they show
  everywhere and fade out as you scroll past it.
- **Scrolling** turns lights on at the edge where new content enters
  (the bottom when scrolling down), then they go back to sleep.
- **The pointer** carries a little lamplight with it.
- **A click** sends a porchlight ring through the wall; it thins out as
  it travels.
- Demos can talk to it (`lib/wall.ts`): wake a ring from a point, a burst
  of lights, or put the whole wall to sleep (the sleep demo does).
- It drifts at a third of the scroll speed, so it sits behind the page.
- With a mouse it has a little depth: it leans up to 6 px away from the
  pointer on a soft spring and settles; the lit panes lead the outlines
  by a pixel or two while it moves and land back on them. Not on touch
  screens, not under reduced motion.
- When the last light is out, it stops drawing. Nothing ticks at rest.

### The frame

The page is ruled like a sheet: two hairline **rails** at the edges of the
content column for the whole length, a full-width **rule** opening each
section, and a **lit mark** where rule meets rail. Under the rule, the
section is labelled like a Kennel tab: number, name, and its key on the
right (`03 restarts`, `04 sleep ... alt shift z`).

### Windows of the app

Product drawings are live HTML copies of the app inside one shared frame
(`<AppWindow />`, `.window`): radius 14, a 1 px ring at white 9%, a lit
top edge (inset white 6%), and a deep soft drop shadow. Inside, the app's
own colors and JetBrains Mono. Never a screenshot as the hero, never fake
macOS traffic lights (Kennel is a Linux app first; its header is title,
path, status, memory).

### Light, not decoration

- **Porch glow**: the light porchlight casts on the page, a faint amber
  ellipse (7% at the centre, gone by 78%) under the one thing waiting in a
  drawing. One per drawing at most, and only where something waits.
- **Grain**: a fixed noise tile at 3.5%, so night reads as a surface, not
  a void.
- Nothing else: no blobs, auroras, mesh gradients, spotlights, glass
  cards, starfields, dither or ASCII effects.

### Illustration

Flat and geometric, built from panes and marks: 1.5 px strokes, round
caps, chalk at low alpha for structure, lamplight for what's on,
porchlight for what waits. The house (a pitched roof over a grid of pane
windows) is Kennel's one picture; use it for sleep and night. No 3D
renders, no mascots, no dog cartoons, no stock photos.

### Iconography

16 px grid, 1.5 px stroke (2 px beside 600-weight text), round caps and
joins, `currentColor`, outline by default. Lucide is compatible for
general icons. **Arrows are always drawn** (`<Arrow />`), never typed as
glyphs. No emoji in UI.

## Motion

**Wake fast, sleep slow.** Things that respond to you arrive quickly;
things returning to rest take their time. And when nothing is happening,
nothing moves.

| Token | Value | Use |
| --- | --- | --- |
| `--ease-wake` | `cubic-bezier(0.22, 1, 0.36, 1)` | anything arriving: reveals, wake, lights on |
| `--ease-ui` | `cubic-bezier(0.23, 1, 0.32, 1)` | presses, hovers, small UI |
| `--ease-move` | `cubic-bezier(0.65, 0, 0.35, 1)` | something moving across the screen |
| `--ease-sleep` | `cubic-bezier(0.45, 0, 0.25, 1)` | lights going out, tabs falling asleep |
| `--dur-press` | 120 ms | press feedback (scale 0.97) |
| `--dur-hover` | 150 ms | color on hover |
| `--dur-wake` | 220 ms | a mark or pane waking |
| `--dur-reveal` | 700 ms | a heading line or demo arriving, once |
| `--dur-sleep` | 1600 ms | a light going out |
| spring | `{ type: "spring", bounce: 0, duration: 0.4 }` | anything you can grab |
| spring, thrown | `{ type: "spring", bounce: 0.2, duration: 0.45 }` | only after a fling or drag release |

- Loops run only while on screen and while the tab is in front
  (`<Live>`, `useVisible`, `useTick`), and stop when their work is done.
- Marquees ease to a stop under the pointer (about 0.7 s) and ease back
  up (about 0.9 s). They never snap.
- Keyboard actions are instant. A key never waits on an animation.
- Only transform and opacity move; layout never animates.
- **Reduced motion is gentler, not nothing**: fades instead of movement,
  slower loops (spinners at 2.4 s, marquees at a third), the wall without
  drift, pointer light or rings, but still waking and sleeping.

## Voice

Plain, short, true. Outcome first. Words a twelve-year-old knows.

- **Lead with what you get**: "Pull the plug. Keep every session." not "Robust
  session persistence".
- **Short sentences.** One idea each. Cut every word that isn't working.
- **Concrete over clever**: real ids, real keys, real numbers.
  `claude --resume 0f4f834e`, Alt+G, `about 160 MB with five shell tabs`.
- **Every claim is true and checkable.** Numbers say how they were
  measured. A system is named only once Kennel has run on it; one that
  hasn't is "in testing", never "available" or "coming soon".
- **Buttons and menu items are Title Case** ("Open Session…", "Keep
  Copy"); labels, status and sentences are sentence case ("3 awake", "Ask
  before closing a running tab"); headlines are sentence case. Keys are
  written as each system does: Ctrl+Shift+T on Linux and Windows, ⇧⌘T
  on a Mac. keys.json keeps its own lowercase syntax.
- **Compare by category, never by name.** "web dashboards", "editors with
  agents built in". Never name a rival product, company or a real person
  in copy or code comments. The CLIs Kennel runs (Claude, Codex and the
  presets) are named because Kennel runs them, and the footer's trademark
  line names their owners; nothing else.
- **No hype words**: no blazing, seamless, powerful, revolutionary,
  supercharge, unleash, effortless, magic, next-gen, AI-powered, game
  changer. No exclamation marks.
- A little warmth is allowed, from the house picture: "Bring your agents
  home." Never dog puns.

Reading paragraphs open with their point in chalk, then go on in ash:
**"Kennel saves each tab's session id the moment it changes.** A crash
never loses a tab."

## Interaction

- **Focus**: one ring, always the same: a 2 px porchlight outline, 3 px
  off the edge, following the element's radius; chalk instead of
  porchlight on a porchlight button; fields ring their box, not the input.
  No box-shadow rings on focus, so it never doubles.
- **Press**: everything pressable scales to 0.97 in 120 ms.
- **Buttons**: porch (the one action), pane (everything else), quiet
  (text). A button that has a key shows its keycap inside and answers to
  it. A porch button presses down 1 px into its lip as it scales.
- **Drawings say they can be touched**: a pencilled note with a drawn
  arrow beside the part you can touch ("drag me", "tap a window", "hover
  me"), gone once you have touched it, and one small nudge the first time
  the drawing is in view (the plug tugs at its socket, a dark window
  flickers on and off, the folded cards part). Once per visit, never
  looping, never under reduced motion.
- **Keys work**: if the page shows a key, pressing it does the thing.
- **Hover** only where there is a pointer; nothing is hover-only.

## Don'ts

- Amber as decoration, more than one porchlight action on screen (the
  nav's get kennel aside).
- Lavender, purple, blue links, or any terminal-theme palette on the page.
- Gradient text, glowing buttons, glass cards, aurora blobs, spotlight
  cones, dot grids with radial masks, starfields, ASCII or dither effects.
- A pill badge above the headline; logo walls; testimonial grids; icon
  tiles; "trusted by"; a bento of glowing cards.
- Uppercase wide-tracked labels on every section.
- Arrow glyphs in UI. Emoji in UI.
- Loops that run off screen or at rest.
- Rival names anywhere. Claims that aren't true today.

## Bringing it to the app

The app's own "kennel" theme already shares the icon's graphite and the
porchlight accent. To adopt this brand fully: rename the theme tokens to
these names in `desktop/src/ui/theme.rs`, make waiting use porchlight
(`#ffa21a`) rather than the theme's warn yellow, use lamplight for the
working spinner. The app's UI text is in the system's own font, as native
apps are, with Funnel Sans for the wordmark in the sidebar's header. The motion tokens map to
`desktop/src/ui/style.rs` as they are.
