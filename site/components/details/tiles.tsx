"use client";

import { Folder, GitBranch } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import { Band, BandHead } from "@/components/ui/band";
import { Dashes } from "@/components/ui/frame";
import { Keys } from "@/components/ui/keys";
import { AgentGlyph } from "@/components/ui/marks";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";
import "./tiles.css";

const s = {
  tile: "kt-tile",
  crop: "kt-crop",
  arc: "kt-arc",
  cell: "kt-cell",
  cellOn: "kt-cell-on",
  cellPart: "kt-cell-part",
  typed: "kt-typed",
  word: "kt-word",
  ch: "kt-ch",
  caret: "kt-caret",
  after: "kt-after",
  arrive: "kt-arrive",
  slide: "kt-slide",
  pop: "kt-pop",
  menu: "kt-menu",
  trayHalo: "kt-tray-halo",
  path: "kt-path",
  pointer: "kt-pointer",
  swatch: "kt-swatch",
};

// 07 Small things: eight crops of the app, each with one live bit, shown
// one at a time beside the list of them.
// The crops are drawn in the app's own colors and terminal font (--app-*,
// font-term), like every drawing of the app on the page. Nothing moves at
// rest: hovering a tile plays its bit, and "continue" types once on view.

const ICON = { className: "size-3 flex-none", strokeWidth: 1.5, absoluteStrokeWidth: true, "aria-hidden": true } as const;

// The app's working mark, still until the tile is hovered.
function Arc({ size = 10 }: { size?: number }) {
  return (
    <svg viewBox="0 0 10 10" className={`${s.arc} flex-none text-lamp`} style={{ width: size, height: size }} fill="none" aria-hidden>
      <path d="M5 .75A4.25 4.25 0 1 1 .75 5" stroke="currentColor" strokeWidth={1.5} strokeLinecap="round" />
    </svg>
  );
}
function Ring() {
  return <span aria-hidden className="size-2 flex-none rounded-full border-[1.5px] border-app-muted/70" />;
}

// ---------- the crops ----------

function Limits() {
  const lit = 8; // 42% of 20 cells, rounded down; the 9th shows the rest
  return (
    <div className="px-4">
      <p className="flex items-center justify-between text-app-muted">
        plan limits
        <Keys keys="alt+l" />
      </p>
      <p className="mt-2 flex items-baseline gap-2">
        <span className="text-app-fg">claude</span>
        <span className="text-app-muted">5h · 42% · resets 14:00</span>
      </p>
      <div className="mt-2 flex gap-[3px]" aria-hidden>
        {Array.from({ length: 20 }, (_, i) => (
          <span
            key={i}
            className={`${s.cell} ${i < lit ? s.cellOn : i === lit ? s.cellPart : ""}`}
            style={{ "--i": i } as React.CSSProperties}
          />
        ))}
      </div>
      <p className="mt-2 text-app-muted/70">codex · week · 18%</p>
    </div>
  );
}

function Continue({ run }: { run: number }) {
  const word = "continue";
  return (
    <div className="px-4">
      <p className="flex items-center gap-2 text-app-muted">
        <span className="rounded-[4px] bg-app-side px-1.5 shadow-[inset_0_0_0_1px_var(--app-line)]">continue at 02:00</span>
      </p>
      <p className="mt-2 text-app-muted">usage limit reached · resets 02:00</p>
      <div key={run} className={run ? s.typed : ""}>
        <p className="mt-1 flex">
          <span className="w-[2ch] text-app-muted">&gt;</span>
          <span className={`relative ${s.word}`}>
            {[...word].map((c, i) => (
              <span key={i} className={s.ch} style={{ "--i": i } as React.CSSProperties}>
                {c}
              </span>
            ))}
            <span aria-hidden className={s.caret} />
          </span>
        </p>
        <p className={`mt-1 flex items-center gap-2 text-app-muted ${s.after}`}>
          <Arc />
          working · 02:00
        </p>
      </div>
    </div>
  );
}

function Queue() {
  return (
    <div className="px-2.5">
      <p className="flex items-center gap-2 px-2.5 pb-1.5 text-app-muted">
        <Folder {...ICON} />
        api
        <span className="ml-auto">
          <Keys keys="alt+a" />
        </span>
      </p>
      <div className="rounded-[7px] bg-white/[0.045] px-2.5 py-1">
        <p className="flex items-center gap-2">
          <Arc />
          <span className="text-app-fg">fix login 500</span>
        </p>
        <p className="pl-[18px] text-app-muted">main ~/Coding/api</p>
      </div>
      <div className={`mx-2.5 mt-1.5 flex items-center gap-2 rounded-[6px] bg-app-side px-2 py-1 shadow-[inset_0_0_0_1px_var(--app-line)] ${s.arrive}`}>
        <span className="text-app-muted">queued</span>
        <span className="truncate text-app-fg">then add a test for the + case</span>
      </div>
    </div>
  );
}

function Branches() {
  return (
    <div className="px-2.5">
      <div className="px-2.5 py-1">
        <p className="flex items-center gap-2">
          <Ring />
          <span className="text-app-fg">rate limiter</span>
        </p>
        <p className="mt-0.5 flex items-center gap-1.5 pl-4 text-app-muted">
          <span className="inline-flex items-center gap-1 rounded-[4px] bg-app-side px-1.5 text-app-fg shadow-[inset_0_0_0_1px_var(--app-line)]">
            <GitBranch {...ICON} />
            main
          </span>
          ~/Coding/api
        </p>
      </div>
      <div className={`mt-1 rounded-[7px] bg-white/[0.045] px-2.5 py-1 ${s.slide}`}>
        <p className="flex items-center gap-2">
          <Arc />
          <span className="text-app-fg">fix login</span>
          <span className="ml-auto text-app-muted">worktree</span>
        </p>
        <p className="mt-0.5 flex min-w-0 items-center gap-1.5 pl-4 text-app-muted">
          <GitBranch {...ICON} />
          <span className="flex-none">fix/login</span>
          <span className="truncate">~/Coding/api.worktrees/fix-login</span>
        </p>
      </div>
    </div>
  );
}

function Accounts() {
  const folder = (name: string, env: string, tab: string, agent: "claude" | "codex", pop?: boolean) => (
    <div className="relative">
      <p className="flex items-center gap-2 px-2.5 py-0.5">
        <Folder {...ICON} className="size-3 flex-none text-app-muted" />
        <span className="text-app-fg">{name}</span>
        <span className="ml-auto rounded-[4px] bg-app-side px-1.5 text-app-muted shadow-[inset_0_0_0_1px_var(--app-line)]">{env}</span>
      </p>
      <p className="flex items-center gap-2 py-0.5 pr-2.5 pl-[30px] text-app-muted">
        <Ring />
        <span>{tab}</span>
        <span className="ml-auto text-app-muted">
          <AgentGlyph agent={agent} className="size-3" />
        </span>
      </p>
      {pop && (
        <div
          className={`absolute top-[22px] right-1.5 z-10 rounded-[6px] bg-app-side px-2 py-1 text-[10.5px] text-app-fg shadow-[0_0_0_1px_var(--app-line),0_8px_20px_-6px_rgb(0_0_0/0.35)] ${s.pop}`}
        >
          CLAUDE_CONFIG_DIR=~/.claude-work
        </div>
      )}
    </div>
  );
  return (
    <div className="space-y-1.5 px-2">
      {folder("acme", "work", "billing api", "claude", true)}
      {folder("side", "personal", "blog", "codex")}
    </div>
  );
}

// The window is closed and the agents keep working: all that is left on
// screen is the panel's tray, where kennel's icon carries the amber dot
// while a tab waits on you, and its menu (the app's own rows, from
// desktop/src/tray/mod.rs). The menu drops open and the dot sends one ring.
function Tray() {
  return (
    <div className="px-3">
      <div className="flex h-5 items-center justify-end gap-3 rounded-[6px] bg-app-side px-2.5 text-app-muted shadow-[inset_0_0_0_1px_var(--app-line)]">
        {/* Other apps' tray icons, as dim panes. */}
        <span className="size-2.5 rounded-[3px] shadow-[inset_0_0_0_1.25px_color-mix(in_oklab,var(--app-fg)_22%,transparent)]" />
        <span className="size-2.5 rounded-full shadow-[inset_0_0_0_1.25px_color-mix(in_oklab,var(--app-fg)_22%,transparent)]" />
        {/* kennel's tray icon: its three panes, in one color like every
            tray icon, with the dot that means "one needs you". */}
        <span className="relative flex size-3.5 items-center justify-center text-app-fg">
          <svg viewBox="0 0 14 14" className="size-full" fill="none" stroke="currentColor" strokeWidth={1.25} strokeOpacity={0.8}>
            <rect x="4.5" y="1.5" width="8" height="6" rx="1.25" strokeOpacity={0.35} />
            <rect x="3" y="3.75" width="8" height="6" rx="1.25" strokeOpacity={0.55} />
            <rect x="1.5" y="6" width="8" height="6" rx="1.25" />
          </svg>
          <span className="absolute -top-[1px] -right-[2px] size-[5px] rounded-full bg-porch shadow-[0_0_0_1.5px_var(--app-side)]">
            <span className={`${s.trayHalo} absolute -inset-[1.5px] rounded-full border border-porch`} />
          </span>
        </span>
        <span className="tabular-nums">14:02</span>
      </div>
      <div
        className={`${s.menu} mt-[5px] mr-1 ml-auto w-[158px] rounded-[7px] bg-app-side py-[3px] leading-[16px] text-app-fg shadow-[0_0_0_1px_var(--app-line),0_8px_20px_-6px_rgb(0_0_0/0.35)]`}
      >
        <p className="px-2.5">show kennel</p>
        <p className="px-2.5 text-[10px] text-app-muted">waiting on you</p>
        <p className="truncate px-2.5">
          ws leak <span className="text-app-muted">· claude</span>
        </p>
        <div className="my-[3px] h-px bg-app-line" />
        <p className="px-2.5">sleep idle tabs</p>
      </div>
    </div>
  );
}

function Code() {
  return (
    <div className="px-4">
      <p className="flex items-center gap-2">
        <span className="size-[7px] flex-none rounded-full bg-pilot" />
        <span className="text-app-fg">The email is decoded twice, in</span>
      </p>
      <p className="pl-[15px] text-app-fg">
        <span className="relative inline-block">
          <span className={`${s.path} text-app-muted`}>src/main.rs:42</span>
          {/* A mouse pointer, drawn: it glides onto the path on hover. */}
          <svg viewBox="0 0 12 16" className={`${s.pointer} absolute top-[11px] left-[62%] h-4 w-3`} aria-hidden>
            <path
              d="M1 1v12.2l3.1-2.9 2.1 4.6 2-.9-2.1-4.5H10L1 1Z"
              fill="var(--app-fg)"
              stroke="var(--app-bg)"
              strokeWidth="1"
              strokeLinejoin="round"
            />
          </svg>
        </span>
        .
      </p>
      <p className="pl-[15px] text-app-fg">Fixed it, and added a test.</p>
      <p className="mt-2 flex text-app-muted">
        <span className="w-[2ch]">&gt;</span>
      </p>
    </div>
  );
}

// A few of the app's 33 themes, as tiny windows: sidebar, accent dot,
// text lines. These colors stay inside the crop.
const SWATCHES = [
  { bg: "#16161a", side: "#121215", fg: "#ececef", accent: "#ffa21a" },
  { bg: "#282828", side: "#1d2021", fg: "#ebdbb2", accent: "#fe8019" },
  { bg: "#2e3440", side: "#3b4252", fg: "#d8dee9", accent: "#88c0d0" },
  { bg: "#2d353b", side: "#232a2e", fg: "#d3c6aa", accent: "#a7c080" },
  { bg: "#fdf6e3", side: "#eee8d5", fg: "#586e75", accent: "#268bd2" },
  { bg: "#ffffff", side: "#f6f8fa", fg: "#1f2328", accent: "#0969da" },
];

function Themes() {
  return (
    <div className="grid grid-cols-3 gap-2 px-4" aria-hidden>
      {SWATCHES.map((t, i) => (
        <div
          key={i}
          className={`${s.swatch} flex h-[40px] overflow-hidden rounded-[5px] shadow-[0_0_0_1px_rgb(255_255_255/0.08),0_4px_10px_-4px_rgb(0_0_0/0.6)]`}
          style={{ background: t.bg, "--i": i } as React.CSSProperties}
        >
          <span className="flex w-[34%] flex-col gap-[3px] px-[5px] pt-[6px]" style={{ background: t.side }}>
            <span className="size-[5px] rounded-full" style={{ background: t.accent }} />
            <span className="h-[2px] w-full rounded-full opacity-40" style={{ background: t.fg }} />
            <span className="h-[2px] w-3/4 rounded-full opacity-25" style={{ background: t.fg }} />
          </span>
          <span className="flex flex-1 flex-col gap-[4px] px-[6px] pt-[7px]">
            <span className="h-[2px] w-4/5 rounded-full opacity-70" style={{ background: t.fg }} />
            <span className="h-[2px] w-3/5 rounded-full opacity-40" style={{ background: t.fg }} />
            <span className="h-[2px] w-2/3 rounded-full opacity-40" style={{ background: t.fg }} />
            <span className="h-[2px] w-1/3 rounded-full" style={{ background: t.accent }} />
          </span>
        </div>
      ))}
    </div>
  );
}

// ---------- the grid ----------

type Item = { title: string; text: React.ReactNode; keys?: string; crop: (run: number) => React.ReactNode };

const ITEMS: Item[] = [
  { title: "Plan limits in view", text: "Your Claude and Codex limits, and when they reset.", keys: "alt+l", crop: () => <Limits /> },
  {
    title: "Keeps going overnight",
    text: "Hit a limit at 2am? kennel types “continue” the minute it resets.",
    crop: (run) => <Continue run={run} />,
  },
  {
    title: "Queue the next message",
    text: "Type it while the agent works; it goes in when the turn ends.",
    keys: "alt+a",
    crop: () => <Queue />,
  },
  { title: "Branches and worktrees", text: "Every row shows its branch. Start a tab in a fresh worktree.", crop: () => <Branches /> },
  {
    title: "Two accounts, side by side",
    text: "Folders carry their own environment: work in one, personal in another.",
    crop: () => <Accounts />,
  },
  {
    title: "Close the window, not the work",
    text: "Your agents keep working with the window closed, and kennel still tells you when one needs you.",
    crop: () => <Tray />,
  },
  {
    title: "A terminal that knows code",
    text: (
      <>
        Click <span className="t-code text-chalk/90">src/main.rs:42</span> to open your editor there. Hover an image to see it.
      </>
    ),
    crop: () => <Code />,
  },
  { title: "33 themes", text: "Every one checked for contrast, light and dark.", crop: () => <Themes /> },
];

// How long each one shows when they take turns.
const TURN = 4200;

// The heading and the eight as a list on the left; the one picked, as a
// large crop of the app, on the right. They take turns while the band is on
// screen, a bar filling under the one showing; hovering a name shows it,
// and once you click one they stop taking turns. Each crop plays its live
// bit as it comes up ([data-play]).
export function Tiles() {
  const [ref, on] = useVisible<HTMLDivElement>();
  const reduce = usePrefersReducedMotion();
  const [active, setActive] = useState(0);
  const [held, setHeld] = useState(false);
  const [picked, setPicked] = useState(false);
  const playing = on && !reduce && !held && !picked;

  useEffect(() => {
    if (!playing) return;
    const t = setTimeout(() => setActive((a) => (a + 1) % ITEMS.length), TURN);
    return () => clearTimeout(t);
  }, [playing, active]);

  const item = ITEMS[active];
  return (
    <div ref={ref} onPointerEnter={(e) => e.pointerType === "mouse" && setHeld(true)} onPointerLeave={() => setHeld(false)}>
      <Band
        glow="details"
        side={
          <>
            <BandHead title={["The small things,", "done for you."]} lede="The chores between your prompts, handled." />
            <ul className="pb-4">
              {ITEMS.map((it, i) => {
                const on = i === active;
                return (
                  <li key={it.title} className="relative">
                    <Dashes className="absolute inset-x-0 top-0" />
                    <button
                      type="button"
                      aria-pressed={on}
                      onClick={() => {
                        setActive(i);
                        setPicked(true);
                      }}
                      onPointerEnter={(e) => e.pointerType === "mouse" && setActive(i)}
                      className={`t-title relative flex w-full cursor-pointer items-center px-6 py-2.5 text-left text-[15px] transition-colors duration-200 sm:px-10 ${
                        on ? "text-chalk" : "text-smoke hover:text-ash"
                      }`}
                    >
                      {it.title}
                      {/* The turn's progress, along the row's foot. */}
                      {playing && on && (
                        <span aria-hidden className="absolute inset-x-6 bottom-0 h-px overflow-hidden sm:inset-x-10">
                          <motion.span
                            key={active}
                            className="block size-full origin-left bg-chalk"
                            initial={{ scaleX: 0 }}
                            animate={{ scaleX: 1 }}
                            transition={{ duration: TURN / 1000, ease: "linear" }}
                          />
                        </span>
                      )}
                    </button>
                  </li>
                );
              })}
            </ul>
          </>
        }
        art={
          <div className="grid w-full max-w-[540px]">
            <AnimatePresence initial={false} mode="popLayout">
              <motion.div
                key={active}
                className="[grid-area:1/1]"
                initial={reduce ? { opacity: 0 } : { opacity: 0, y: 8, filter: "blur(3px)" }}
                animate={{ opacity: 1, y: 0, filter: "blur(0px)" }}
                exit={reduce ? { opacity: 0 } : { opacity: 0, y: -6, filter: "blur(3px)" }}
                transition={{ type: "spring", bounce: 0, duration: 0.35 }}
              >
                {/* Drawn at the app's size, shown half again as large. */}
                <div className={s.tile} data-play={reduce ? undefined : ""}>
                  <div className={`${s.crop} [zoom:1.1] sm:[zoom:1.5]`} aria-hidden>
                    {item.crop(1)}
                  </div>
                </div>
                <p className="t-small mt-5 min-h-[3lh] max-w-[46ch] text-ash">
                  {item.text}
                  {item.keys && <span className="sr-only"> Key: {item.keys}.</span>}
                </p>
              </motion.div>
            </AnimatePresence>
          </div>
        }
      />
    </div>
  );
}
