"use client";

import { createContext, useContext, useLayoutEffect, useRef, useState } from "react";
import { Gauge, GitBranch, GitCompare, PanelLeftClose, Plus, Search, X } from "lucide-react";
import { AccountHead, LimitLine } from "@/components/hero/parts";
import { Icon, ICON_SM, UnseenPip } from "@/components/ui/app-icons";
import { AppWindow, Island, LAYER } from "@/components/ui/app-window";
import { AppKeys } from "@/components/ui/keys";
import { AgentGlyph, Braille, StatusMark, type Agent, type Status } from "@/components/ui/marks";
import "./side.css";

// The drawings of "Many agents, side by side": pieces of the app as it is
// now, in its own theme and at its own sizes (desktop/src/ui/style.rs),
// drawn at a fixed design size and scaled down to fit a phone. Each plays
// one short moment when it takes its turn (side.css); the names, figures
// and sessions in them are examples.

// Whether the band is on screen: text spinners tick only then (the CSS
// ones pause with the band's data-live box).
export const LiveArt = createContext(false);

const W = 560;
const H = 340;

const d = (ms: number) => ({ "--d": `${ms}ms` }) as React.CSSProperties;

// Drawn at W x H and scaled down, never up, to the room it has: the text
// keeps its proportions and the drawing never reflows into something the
// app doesn't look like.
export function Scaled({ children }: { children: React.ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  const [k, setK] = useState(1);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const measure = () => setK(Math.min(1, el.clientWidth / W));
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  return (
    <div ref={box} className="w-full max-w-[560px] min-w-0 overflow-hidden" style={{ height: H * k }}>
      <div style={{ width: W, height: H, transform: k < 1 ? `scale(${k})` : undefined, transformOrigin: "0 0" }}>{children}</div>
    </div>
  );
}

// ---------- shared pieces ----------

// A pane header's trail: the logo of what the tab runs, "folder / tab" and
// its state when it says something. `quiet` is a pane without the keys,
// whose name goes a step quieter.
function Trail({
  folder,
  name,
  status,
  agent,
  small = false,
  quiet = false,
}: {
  folder?: string;
  name: string;
  status?: Status;
  agent?: Agent;
  small?: boolean;
  quiet?: boolean;
}) {
  return (
    <div className={`flex flex-none items-center gap-2 pr-2 pl-3 ${small ? "h-9" : "h-11"}`}>
      <span className={`flex min-w-0 items-center gap-1.5 leading-5 ${small ? "text-[13px]" : "text-[14px]"}`}>
        {agent && <AgentGlyph agent={agent} className="mr-0.5 text-app-secondary" />}
        {folder && (
          <>
            <span className="flex-none text-app-muted">{folder}</span>
            <span aria-hidden className="text-app-muted">
              /
            </span>
          </>
        )}
        <span className={`truncate font-medium ${quiet ? "text-app-muted" : "text-app-fg"}`}>{name}</span>
      </span>
      {status && (status === "working" || status === "waiting") && (
        <span className={`flex flex-none items-center gap-1.5 text-[12px] ${status === "waiting" ? "text-app-warn" : "text-app-secondary"}`}>
          <StatusMark status={status} label={false} />
          {status === "waiting" ? "Waiting on you" : "Working"}
        </span>
      )}
    </div>
  );
}

type Out = [kind: "you" | "agent" | "tool" | "out" | "spin", text: string];

function Lines({ lines, dim = false }: { lines: Out[]; dim?: boolean }) {
  const live = useContext(LiveArt);
  return (
    <div className={`min-h-0 flex-1 overflow-hidden px-3 font-term text-[11.5px] leading-[1.65] ${dim ? "opacity-60" : ""}`}>
      {lines.map(([k, t], i) => {
        if (k === "you")
          return (
            <p key={i} className="my-0.5 truncate rounded-[4px] bg-app-fg/[0.06] px-1.5 text-app-fg">
              <span className="text-app-muted">&gt; </span>
              {t}
            </p>
          );
        if (k === "tool") {
          const [name, rest] = t.split("(");
          return (
            <p key={i} className="truncate text-app-fg">
              <span className="text-app-ok">● </span>
              <span className="font-semibold">{name}</span>
              <span className="text-app-muted">({rest}</span>
            </p>
          );
        }
        if (k === "out")
          return (
            <p key={i} className="truncate pl-[2ch] text-app-muted">
              └ {t}
            </p>
          );
        if (k === "spin")
          return (
            <p key={i} className="truncate text-app-muted">
              <Braille active={live} className="text-app-working" /> {t}
            </p>
          );
        return (
          <p key={i} className="truncate text-app-fg">
            <span className="text-app-fg/80">● </span>
            {t}
          </p>
        );
      })}
    </div>
  );
}

// A sidebar row as the app draws it, one line or two: the logo before the
// name on a row that runs something other than most (`agent`), or its
// empty column (`room`); a waiting row keeps its ring and an amber
// "Waiting" pill, with no wash; the second line is in the interface's type.
function TabRow({
  name,
  status,
  agent,
  room = false,
  active = false,
  second,
  end,
  unseen = false,
  asleep = false,
}: {
  name: string;
  status?: Status;
  agent?: Agent;
  room?: boolean;
  active?: boolean;
  second?: React.ReactNode;
  end?: React.ReactNode;
  unseen?: boolean;
  asleep?: boolean;
}) {
  const waiting = status === "waiting";
  const shows = status === "working" || status === "waiting";
  return (
    <div className={`flex flex-col justify-center rounded-[6px] pr-2.5 pl-3 ${second ? "h-[52px]" : "h-9"} ${active ? "bg-app-selected" : ""}`}>
      <div className="flex items-center gap-2">
        <span className="flex w-3 flex-none justify-center">
          {shows ? <StatusMark status={status} label={false} halo={waiting} /> : unseen ? <span className="size-[7px] rounded-full bg-app-unseen" /> : null}
        </span>
        {agent && <AgentGlyph agent={agent} className="text-app-secondary" />}
        {!agent && room && <span aria-hidden className="w-4 flex-none" />}
        <span className={`min-w-0 flex-1 truncate text-[14px] leading-5 ${asleep ? "text-app-asleep" : "text-app-fg"}`}>{name}</span>
        {waiting && (
          <span className="flex h-5 flex-none items-center rounded-[4px] bg-app-warn/[0.14] px-1 text-[12px] text-app-warn">Waiting</span>
        )}
        {end}
        {unseen && shows && <UnseenPip />}
      </div>
      {second && (
        <div className={`mt-0.5 flex items-center gap-1 text-[12px] leading-4 text-app-secondary ${agent || room ? "pl-11" : "pl-5"}`}>{second}</div>
      )}
    </div>
  );
}

// ---------- split view ----------

// Three tabs on screen at once: one pane on the left, two stacked on the
// right. The third drops in where its outline showed first. The pane with
// the keys has the accent's thin ring just inside it; the others' names go
// quieter and their terminals sit under a faint veil.
function Veil() {
  return <div aria-hidden className="pointer-events-none absolute inset-0 rounded-[inherit] bg-app-side/35" />;
}

export function SplitArt() {
  return (
    <AppWindow>
      <div className="flex gap-1.5 p-1.5" style={{ height: H }}>
        <Island className="relative flex flex-1 flex-col">
          <div aria-hidden className="pointer-events-none absolute inset-0.5 rounded-[8px] border border-app-accent/70" />
          <Trail folder="api" name="fix login 500" status="working" agent="claude" />
          <Lines
            lines={[
              ["you", "login returns 500 on plus-sign emails"],
              ["tool", "Read(src/auth/login.rs)"],
              ["out", "Read 84 lines"],
              ["tool", "Read(src/auth/email.rs)"],
              ["out", "Read 41 lines"],
              ["agent", "The email is decoded twice."],
              ["tool", "Update(src/auth/email.rs)"],
              ["out", "1 addition, 2 removals"],
              ["tool", "Bash(cargo test auth)"],
              ["spin", "Running 15 tests"],
            ]}
          />
        </Island>
        <div className="flex flex-1 flex-col gap-1.5">
          <Island className="relative flex flex-1 flex-col">
            <Trail folder="site" name="hero copy" status="waiting" agent="claude" small quiet />
            <Lines
              lines={[
                ["agent", "Three options. Which one?"],
                ["out", "1. Your agents, where you left them"],
              ]}
            />
            <Veil />
          </Island>
          <div className="relative flex-1">
            <div className="kv-ghost absolute inset-0 rounded-[10px] border border-dashed border-app-accent" style={d(200)} />
            <Island className="kv-drop relative flex h-full flex-col" style={d(1500)}>
              <Trail name="release notes" agent="codex" small quiet />
              <Lines
                lines={[
                  ["you", "draft the notes for 0.1.0"],
                  ["agent", "Wrote RELEASE.md."],
                ]}
              />
              <Veil />
            </Island>
          </div>
        </div>
      </div>
    </AppWindow>
  );
}

// ---------- workspaces ----------

const SPACES = [
  { name: "Main", tabs: 6, note: "" },
  { name: "Client work", tabs: 4, note: "1 waiting" },
  { name: "Side project", tabs: 2, note: "2 working" },
];

// The workspaces palette (alt+shift+space) over a dimmed window: each set
// of folders and tabs with what it is up to; a digit goes to one.
export function WorkspacesArt() {
  return (
    <AppWindow>
      <div className="relative flex" style={{ height: H }}>
        <div className="flex w-[180px] flex-none flex-col px-2 pt-11">
          <TabRow name="fix login 500" status="working" />
          <TabRow name="rate limiter" />
          <TabRow name="hero copy" active />
          <TabRow name="release notes" asleep />
        </div>
        <Island className="my-1.5 mr-1.5 flex-1">
          <Trail folder="site" name="hero copy" agent="claude" />
        </Island>
        <div className="absolute inset-0 bg-app-scrim" />
        <div className={`absolute top-[34px] left-1/2 w-[400px] -translate-x-1/2 overflow-hidden rounded-[12px] ${LAYER}`}>
          <div className="flex h-12 items-center gap-2.5 px-4">
            <Icon of={Search} className="text-app-muted" />
            <span className="text-[15px] text-app-muted">Workspaces</span>
          </div>
          <div className="h-px bg-app-line" />
          <div className="relative p-1.5">
            <div className="kv-step absolute top-1.5 right-1.5 left-1.5 h-10 rounded-[6px] bg-app-selected" style={{ ...d(900), "--from": "0px", transform: "translateY(40px)" } as React.CSSProperties} />
            {SPACES.map((s, i) => (
              <div key={s.name} className="relative flex h-10 items-center gap-3 px-3">
                <span className="w-3 text-[12px] tabular-nums text-app-muted">{i + 1}</span>
                <span className="text-[14px] text-app-fg">{s.name}</span>
                <span className="text-[12px] text-app-muted">{s.tabs} tabs</span>
                {s.note && (
                  <span className={`ml-auto text-[12px] ${s.note.includes("waiting") ? "text-app-warn" : "text-app-muted"}`}>{s.note}</span>
                )}
              </div>
            ))}
          </div>
          <div className="flex h-10 items-center gap-4 border-t border-app-line px-4 text-[12px] text-app-muted">
            <span className="flex items-center gap-1.5">
              <AppKeys keys="n" /> New
            </span>
            <span className="flex items-center gap-1.5">
              <AppKeys keys="r" /> Rename
            </span>
            <span className="flex items-center gap-1.5">
              <AppKeys keys="a" /> Account
            </span>
          </div>
        </div>
      </div>
    </AppWindow>
  );
}

// ---------- race ----------

const LANES = [
  { agent: "claude" as Agent, who: "Claude", plus: 84, minus: 12, files: 3, done: 1300, keep: true },
  { agent: "codex" as Agent, who: "Codex", plus: 131, minus: 40, files: 5, done: 2300, keep: false },
  { agent: "claude" as Agent, who: "Claude · opus", plus: 62, minus: 9, files: 2, done: 3100, keep: false },
];

// The compare view (alt+shift+r): one task, three lanes, each its own
// worktree off the same commit. They finish one by one with what each
// changed, and one is kept.
export function RaceArt() {
  return (
    <AppWindow>
      <div className="p-1.5" style={{ height: H }}>
        <Island className="flex h-full flex-col">
          <div className="flex h-11 flex-none items-center gap-2 px-4">
            <Icon of={GitCompare} className="text-app-muted" />
            <span className="truncate text-[14px] font-medium text-app-fg">Race: add rate limiting to the public routes</span>
          </div>
          <div className="grid flex-1 grid-cols-3 gap-1.5 px-1.5 pb-1.5">
            {LANES.map((l) => (
              <div key={l.who} className="flex flex-col rounded-[10px] bg-app-raised p-3 shadow-[0_0_0_1px_var(--app-edge)]">
                <div className="flex items-center gap-2">
                  <AgentGlyph agent={l.agent} className="text-app-secondary" />
                  <span className="truncate text-[13px] font-medium text-app-fg">{l.who}</span>
                </div>
                <div className="relative mt-3 h-5">
                  <span className="kv-out absolute inset-0 flex items-center gap-1.5 text-[12px] text-app-muted" style={d(l.done)}>
                    <StatusMark status="working" label={false} /> Working
                  </span>
                  <span className="kv-fade absolute inset-0 flex items-center gap-1.5 text-[12px] text-app-fg" style={d(l.done)}>
                    <span className="size-[7px] rounded-full bg-app-unseen" /> Finished
                  </span>
                </div>
                <div className="kv-fade mt-2 text-[12px] tabular-nums" style={d(l.done + 120)}>
                  <span className="text-app-ok">+{l.plus}</span> <span className="text-app-danger">−{l.minus}</span>
                  <span className="text-app-muted">, {l.files} files</span>
                </div>
                <div className="kv-fade mt-2 space-y-1 font-term text-[11px] text-app-muted" style={d(l.done + 200)}>
                  <p className="truncate">src/middleware/limit.rs</p>
                  <p className="truncate">src/routes.rs</p>
                  {l.files > 2 && <p className="truncate">tests/limit.rs</p>}
                </div>
                <div className="mt-auto pt-3">
                  {l.keep ? (
                    <span className="kv-fade flex h-8 items-center justify-center rounded-[6px] bg-app-fg text-[13px] font-medium text-app-bg" style={d(3700)}>
                      Keep This One…
                    </span>
                  ) : (
                    <span className="flex h-8 items-center justify-center rounded-[6px] bg-app-fg/[0.07] text-[13px] text-app-muted">
                      Keep This One…
                    </span>
                  )}
                </div>
              </div>
            ))}
          </div>
        </Island>
      </div>
    </AppWindow>
  );
}

// ---------- peek ----------

// Holding alt+shift and pressing v: the tab you were on before, live, in a
// card over the pane, without leaving yours.
export function PeekArt() {
  return (
    <AppWindow>
      <div className="p-1.5" style={{ height: H }}>
        <Island className="relative flex h-full flex-col">
          <Trail folder="api" name="fix login 500" status="working" agent="claude" />
          <Lines
            dim
            lines={[
              ["you", "login returns 500 on plus-sign emails"],
              ["tool", "Read(src/auth/login.rs)"],
              ["agent", "The email is URL-decoded twice."],
              ["tool", "Update(src/auth/email.rs)"],
              ["spin", "Running 15 tests"],
            ]}
          />
          <div className="absolute inset-x-0 bottom-3 flex justify-center">
            <span className="flex items-center gap-2 text-[12px] text-app-muted">
              <AppKeys keys="v" /> one further back <span className="w-2" /> <AppKeys keys="enter" /> go there
            </span>
          </div>
          <div
            className={`kv-peek absolute top-[46px] left-1/2 flex h-[210px] w-[72%] -translate-x-1/2 flex-col overflow-hidden rounded-[12px] ${LAYER}`}
            style={d(500)}
          >
            <Trail folder="site" name="hero copy" status="working" agent="claude" small />
            <Lines
              lines={[
                ["you", "1"],
                ["agent", "Going with 1."],
                ["tool", "Update(app/page.tsx)"],
                ["out", "Updated 1 line"],
                ["spin", "Checking the build"],
              ]}
            />
          </div>
        </Island>
      </div>
    </AppWindow>
  );
}

// ---------- the mini window ----------

const MINI = [
  { name: "hero copy", detail: "Asks: which headline?", status: "waiting" as Status, share: "" },
  { name: "fix login 500", detail: "Working", status: "working" as Status, share: "~12%" },
  { name: "rate limiter", detail: "Working", status: "working" as Status, share: "~4%" },
  { name: "release notes", detail: "Finished", status: "running" as Status, share: "~2%" },
];

// The mini window (alt+shift+m): from every workspace, the tabs waiting on
// you and what they ask, the ones working and the ones that finished, each
// with its share of the 5-hour window. It sits over your other apps.
export function MiniArt() {
  return (
    <div className="relative" style={{ width: W, height: H }}>
      {/* Another app's window behind it, out of focus. */}
      <div className="absolute inset-x-6 top-5 bottom-0 rounded-[12px] bg-foreground/[0.04] shadow-[0_0_0_1px_var(--rule)]">
        <div className="flex h-8 items-center gap-1.5 px-3">
          <span className="size-2 rounded-full bg-foreground/15" />
          <span className="size-2 rounded-full bg-foreground/15" />
          <span className="size-2 rounded-full bg-foreground/15" />
        </div>
        <div className="space-y-2 px-4 pt-3">
          {[78, 64, 70, 40, 58].map((w, i) => (
            <div key={i} className="h-2 rounded-full bg-foreground/[0.06]" style={{ width: `${w}%` }} />
          ))}
        </div>
      </div>
      <div className="kv-in absolute top-0 right-2 w-[320px]" style={d(200)}>
        <AppWindow className="shadow-[var(--app-shadow)]">
          <div className="flex h-9 items-center gap-2 px-3">
            <span className="text-[13px] font-medium text-app-muted">1 waiting · 2 working · 1 finished</span>
            <span className="ml-auto text-app-muted">
              <Icon of={X} size={ICON_SM} />
            </span>
          </div>
          <div className="space-y-0.5 px-1 pt-1 pb-1">
            {MINI.map((r, i) => (
              <div
                key={r.name}
                className={`kv-in flex h-12 items-center gap-2.5 rounded-[6px] px-3 ${r.status === "waiting" ? "bg-app-wash" : ""}`}
                style={d(350 + i * 70)}
              >
                <span className="flex w-3 flex-none justify-center">
                  {r.status === "running" ? <span className="size-[7px] rounded-full bg-app-unseen" /> : <StatusMark status={r.status} label={false} halo={r.status === "waiting"} />}
                </span>
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-[14px] leading-5 text-app-fg">{r.name}</span>
                  <span className={`block truncate text-[13px] leading-[18px] ${r.status === "waiting" ? "text-app-warn" : "text-app-muted"}`}>
                    {r.detail}
                  </span>
                </span>
                {r.share && <span className="text-[12px] tabular-nums text-app-muted">{r.share}</span>}
              </div>
            ))}
          </div>
        </AppWindow>
      </div>
    </div>
  );
}

// ---------- ports and changes ----------

// Rows with Settings › Tabs › "Show a second line on tab rows": a dev
// server's port, which a click opens in your browser, and what an agent
// left uncommitted.
export function RowsArt() {
  return (
    <AppWindow>
      <div className="flex" style={{ height: H }}>
        <div className="flex w-[300px] flex-none flex-col">
          <div className="flex h-11 items-center gap-1 pr-1.5 pl-5">
            <span className="text-[15px] font-medium text-app-fg">kennel</span>
            <span className="ml-1 px-2 text-[13px] font-medium text-app-muted">2 working</span>
            <span className="ml-auto flex text-app-muted">
              <span className="flex size-7 items-center justify-center">
                <Icon of={Plus} />
              </span>
              <span className="flex size-7 items-center justify-center">
                <Icon of={PanelLeftClose} />
              </span>
            </span>
          </div>
          <div className="space-y-0.5 px-2 pt-1">
            <TabRow
              name="bun run dev"
              agent="shell"
              active
              second={
                <>
                  <span className="truncate">site</span>
                  <span className="relative ml-auto font-term text-app-fg underline decoration-app-muted/60 underline-offset-2">
                    :3000
                    <span className="kv-tap pointer-events-none absolute -top-1 left-1 size-3.5 rounded-full border-[1.5px] border-app-fg/45 bg-app-fg/10" style={d(900)} />
                  </span>
                </>
              }
            />
            <TabRow
              name="fix login 500"
              status="working"
              agent="claude"
              second={
                <>
                  <span className="truncate">api</span>
                  <span className="kv-fade ml-auto flex-none tabular-nums" style={d(1600)}>
                    <span className="text-app-ok">+120</span> <span className="text-app-danger">−30</span>, 4 files
                  </span>
                </>
              }
            />
            <TabRow
              name="rate limiter"
              status="working"
              agent="codex"
              second={
                <>
                  <Icon of={GitBranch} size={ICON_SM} className="text-app-secondary" />
                  <span className="truncate">limits</span>
                  <span className="ml-auto flex-none tabular-nums">
                    <span className="text-app-ok">+48</span> <span className="text-app-danger">−6</span>, 2 files
                  </span>
                </>
              }
            />
            <TabRow name="release notes" agent="codex" unseen second={<span className="truncate">kennel</span>} />
          </div>
        </div>
        <Island className="my-1.5 mr-1.5 flex flex-1 flex-col">
          <Trail name="bun run dev" agent="shell" />
          <div className="px-3 font-term text-[11.5px] leading-[1.65] text-app-muted">
            <p className="truncate">~/Coding/site $ bun run dev</p>
            <p className="truncate text-app-fg">Ready on http://localhost:3000</p>
          </div>
          <div className={`kv-fade absolute right-3 bottom-3 left-3 rounded-[8px] px-3 py-2 text-[12px] text-app-fg ${LAYER}`} style={d(1500)}>
            Opening http://localhost:3000 in your browser
          </div>
        </Island>
      </div>
    </AppWindow>
  );
}

// ---------- another account at the limit ----------

// Two Claude accounts in the usage popover, and the toast at 80% of one
// window offering to continue the tab at work on the other, which has room.
// Nothing switches by itself.
export function AccountsArt() {
  return (
    <AppWindow>
      <div className="relative flex" style={{ height: H }}>
        <div className="w-[200px] flex-none px-2 pt-11">
          <TabRow name="fix login 500" status="working" active />
          <TabRow name="hero copy" />
        </div>
        <Island className="my-1.5 mr-1.5 flex-1">
          <Trail folder="api" name="fix login 500" status="working" agent="claude" />
        </Island>
        <div className={`kv-in absolute top-[40px] left-3 w-[300px] rounded-[8px] ${LAYER}`} style={d(100)}>
          {[
            { tag: "personal", plan: "Max plan", rows: [{ name: "5-hour", used: 80, left: "1h 12m" }, { name: "Weekly", used: 54, left: "4d 2h" }] },
            { tag: "work", plan: "Max plan", rows: [{ name: "5-hour", used: 12, left: "3h 40m" }, { name: "Weekly", used: 31, left: "5d 6h" }] },
          ].map((a, k) => (
            <div key={a.tag} className={`px-3 pt-2.5 pb-2 ${k ? "border-t border-app-line" : ""}`}>
              <AccountHead agent="claude" account="Claude" name={a.tag} plan={a.plan} />
              <div className="mt-1">
                {a.rows.map((r) => (
                  <LimitLine key={r.name} {...r} />
                ))}
              </div>
            </div>
          ))}
        </div>
        <div className={`kv-in absolute right-2.5 bottom-2.5 w-[372px] rounded-[12px] p-3 ${LAYER}`} style={d(1400)}>
          <div className="flex items-start gap-3">
            <span className="flex h-5 items-center text-app-muted">
              <Icon of={Gauge} />
            </span>
            <span className="min-w-0 flex-1">
              <span className="block text-[14px] leading-5 text-app-fg">Claude usage: 5-hour window at 80%.</span>
              <span className="block text-[13px] leading-5 text-app-muted">Resets in 1 hour 12 minutes. Continue fix login 500 on work (31% used).</span>
            </span>
            <span className="flex h-7 flex-none items-center rounded-[6px] bg-app-fg/[0.08] px-2.5 text-[13px] font-medium text-app-fg">Continue</span>
          </div>
        </div>
      </div>
    </AppWindow>
  );
}
