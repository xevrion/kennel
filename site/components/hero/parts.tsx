"use client";

import { forwardRef, useLayoutEffect, useRef, useState } from "react";
import {
  ChevronDown,
  Copy,
  Ellipsis,
  History,
  Inbox,
  Moon,
  PanelLeftClose,
  Plus,
  Search,
  Settings,
  type LucideIcon,
} from "lucide-react";
import { Icon, ICON_SM, UnseenPip } from "@/components/ui/app-icons";
import { LAYER } from "@/components/ui/app-window";
import { AppKeys } from "@/components/ui/keys";
import { AgentGlyph, Braille, StatusMark, type Status } from "@/components/ui/marks";
import { matchSessions, resumeLine, type DiskSession, type Line, type TabDef } from "./data";
import css from "./styles";

// The pieces of the hero's window, drawn as the app draws them now
// (desktop/src/ui: sidebar.rs, tab_row.rs, pane.rs, picker.rs, usage.rs,
// toasts.rs): rows as Settings › Tabs draws them with the second line
// off, 36 px tall with 14 px names, a status mark only when it says
// something, the logo of what a tab runs before its name, the pane as an
// island with its "folder / tab" trail, the usage meter at the sidebar's
// foot, and overlays as layers over a dimmed window.

/** `draft` is what is typed into the tab's prompt and not sent yet;
    `unseen` a turn that finished while you were on another tab. */
export type TabState = { status: Status; mb: number; shown: number; resumed: boolean; draft?: string; unseen?: boolean };

// The app's words for a state, sentence case as its interface is.
export const stateWord: Record<Status, string> = {
  working: "Working",
  waiting: "Waiting on you",
  running: "Running",
  asleep: "Asleep",
};

// A status mark that wakes (scale 0.2 to 1, 220 ms) or falls asleep (a slow
// fade) whenever its state changes.
export function Mark({ status, size = "sm" }: { status: Status; size?: "sm" | "md" }) {
  return (
    <span key={status} className={status === "asleep" ? css.markSleep : css.markWake}>
      <StatusMark status={status} size={size} label={false} halo={status === "waiting"} />
    </span>
  );
}

// An icon of the chrome's: a 28 px hit area round a 16 px icon, muted.
// Drawn, not a control: the hero's real controls are its rows, the count,
// the jump field and the picker.
function ChromeIcon({ of, label, warn = false }: { of: LucideIcon; label: string; warn?: boolean }) {
  return (
    <span
      aria-hidden
      title={label}
      className={`flex size-7 flex-none items-center justify-center rounded-[6px] ${warn ? "text-app-warn" : "text-app-muted"}`}
    >
      <Icon of={of} />
    </span>
  );
}

// ---------- the sidebar ----------

// The header: the wordmark, the count that leads with what most wants you
// (it opens the usage popover, as alt+l does), the inbox only while
// something in it is new (amber while something waits on you), and the
// new tab and hide buttons. A new folder is in +'s right-click menu.
export function SidebarHeader({
  waiting,
  working,
  awake,
  compact,
  countLit,
  inbox,
  onCount,
}: {
  waiting: number;
  working: number;
  awake: number;
  compact: boolean;
  countLit: boolean;
  /** Something in the inbox is new. */
  inbox: boolean;
  onCount?: () => void;
}) {
  const [n, word, tone] =
    waiting > 0
      ? [waiting, "waiting", "text-app-warn"]
      : working > 0
        ? [working, "working", "text-app-muted"]
        : [awake, "awake", "text-app-muted"];
  const count = (
    <span className="flex items-center gap-1 tabular-nums">
      <span>{n}</span>
      <span>{word}</span>
    </span>
  );
  return (
    <div className={`${css.enter} flex h-11 flex-none items-center gap-0.5 pr-1.5 pl-5`} style={{ "--n": 0 } as React.CSSProperties}>
      <span className="text-[15px] leading-5 font-medium tracking-[-0.01em] text-app-fg">kennel</span>
      {onCount ? (
        <button
          type="button"
          onClick={onCount}
          data-lit={countLit}
          aria-label={`${n} ${word}: show usage`}
          aria-expanded={countLit}
          aria-controls={USAGE_ID}
          className={`${css.ghost} focus-inset relative ml-1 flex h-7 items-center rounded-[6px] px-2 text-[13px] font-medium ${tone} pointer-coarse:before:absolute pointer-coarse:before:-inset-y-2 pointer-coarse:before:inset-x-0 pointer-coarse:before:content-['']`}
        >
          {count}
        </button>
      ) : (
        <span className={`ml-1 flex h-7 items-center px-2 text-[13px] font-medium ${tone}`}>{count}</span>
      )}
      <span className="flex-1" />
      {inbox && <ChromeIcon of={Inbox} label="Inbox" warn={waiting > 0} />}
      <ChromeIcon of={Plus} label="New tab" />
      {!compact && <ChromeIcon of={PanelLeftClose} label="Hide sidebar" />}
    </div>
  );
}

// A folder's header: the chevron in the status slot, so it lines up with
// the marks of the rows under it, its name as bright as theirs, its count.
export function FolderRow({ name, count, n }: { name: string; count: number; n: number }) {
  return (
    <div className={`${css.enter} flex h-8 items-center gap-2 pr-2.5 pl-3`} style={{ "--n": n } as React.CSSProperties}>
      <span className="flex w-3 flex-none justify-center text-app-muted">
        <Icon of={ChevronDown} size={ICON_SM} />
      </span>
      <span className="min-w-0 flex-1 truncate text-[13px] leading-[18px] font-medium text-app-fg">{name}</span>
      <span className="text-[12px] tabular-nums text-app-muted">{count}</span>
    </div>
  );
}

type RowProps = {
  def: TabDef;
  st: TabState;
  selected: boolean;
  indent: boolean;
  n: number;
  added: boolean;
  /** How long it has worked or waited ("4m", "Waiting 3m"), at the row's end. */
  timer?: string;
  /** On a phone: rows a finger can hit. */
  tall: boolean;
  onHover: () => void;
  onLeave: () => void;
  onFocus: () => void;
  onClick: () => void;
};

// A tab's row: one line. The status slot shows a mark only when it says
// something (working, waiting on you); running and asleep leave it empty
// and a sleeping tab's name goes quiet instead. A finished turn you haven't
// seen puts the blue done dot there. The logo of what the tab runs comes
// before the name on every row, and the end of the line has the timer
// (an amber pill while it waits on you). A waiting row has no wash: its
// ring and pill say it.
export const Row = forwardRef<HTMLButtonElement, RowProps>(function Row(
  { def, st, selected, indent, n, added, timer, tall, onHover, onLeave, onFocus, onClick },
  ref,
) {
  const asleep = st.status === "asleep";
  const shows = st.status === "working" || st.status === "waiting";
  const waiting = st.status === "waiting";
  const said = waiting ? "waiting on you" : st.unseen ? "finished, not seen yet" : stateWord[st.status].toLowerCase();
  return (
    <div className={added ? css.added : css.enter} style={{ "--n": n } as React.CSSProperties}>
      <button
        ref={ref}
        type="button"
        aria-current={selected ? "true" : undefined}
        aria-label={`${def.name}, ${said}${asleep ? ", click to wake" : ""}`}
        onPointerEnter={(e) => e.pointerType === "mouse" && onHover()}
        onPointerLeave={(e) => e.pointerType === "mouse" && onLeave()}
        onFocus={onFocus}
        onClick={onClick}
        className={`${css.row} focus-inset relative flex w-full items-center gap-2 rounded-[6px] pr-2.5 text-left ${
          tall ? "h-11" : "h-9"
        } ${indent ? "pl-[26px]" : "pl-3"}`}
      >
        <span className="flex w-3 flex-none items-center justify-center">
          {shows ? <Mark status={st.status} /> : st.unseen ? <span className="size-[7px] rounded-full bg-app-unseen" /> : null}
        </span>
        <AgentGlyph agent={def.agent} className="text-app-secondary" />
        <span className={`${css.rowName} min-w-0 flex-1 truncate text-[14px] leading-5`} data-asleep={asleep}>
          {def.name}
        </span>
        {timer &&
          (waiting ? (
            <span className="flex h-5 flex-none items-center rounded-[4px] bg-app-warn-pill-fill px-1 text-[12px] tabular-nums text-app-warn-pill">
              {timer}
            </span>
          ) : (
            <span className="flex-none text-[12px] tabular-nums text-app-muted">{timer}</span>
          ))}
        {st.unseen && shows && <UnseenPip />}
      </button>
    </div>
  );
});

// The usage meter over the sidebar's foot: a line for each agent with
// figures, its logo and name and its windows' short figures, grey until
// 80% (amber from there, red from 95). A click opens the usage popover,
// which rises from it.
export const METER = [
  { agent: "claude" as const, name: "Claude", cells: [["5h", 42], ["Week", 61]] as const },
  { agent: "codex" as const, name: "Codex", cells: [["5h", 18], ["Week", 83]] as const },
];

function figureTone(used: number) {
  return used >= 95 ? "text-app-danger" : used >= 80 ? "text-app-warn" : "text-app-fg";
}

export function UsageMeter({ lit, onOpen }: { lit: boolean; onOpen?: () => void }) {
  const said = METER.map((m) => `${m.name}: ${m.cells.map(([n, u]) => `${n === "5h" ? "5-hour window" : "Weekly"} ${u}% used`).join(", ")}`).join(". ");
  return (
    <button
      type="button"
      onClick={onOpen}
      data-lit={lit}
      aria-label={`Plan usage. ${said}`}
      aria-expanded={lit}
      aria-controls={USAGE_ID}
      className={`${css.ghost} focus-inset mx-2 mt-1 flex flex-none flex-col justify-center rounded-[6px] px-3 py-1 text-left`}
    >
      {METER.map((m) => (
        <span key={m.name} className="flex h-6 items-center gap-2 text-[13px]">
          <AgentGlyph agent={m.agent} className="text-app-secondary" />
          <span className="min-w-0 flex-1 truncate text-app-muted">{m.name}</span>
          <span className="flex flex-none gap-2 tabular-nums">
            {m.cells.map(([n, u]) => (
              <span key={n} className="flex gap-1">
                <span className="text-app-muted">{n}</span>
                <span className={`font-medium ${figureTone(u)}`}>{u}%</span>
              </span>
            ))}
          </span>
        </span>
      ))}
    </button>
  );
}

// The foot of the sidebar: the jump field (what opens the quick switcher),
// then your sessions and settings. In the hero the field opens the session
// picker, the palette alt+g brings up.
export function SidebarFooter({ lit, onJump }: { lit: boolean; onJump?: () => void }) {
  return (
    <div className="flex h-12 flex-none items-center gap-1 pr-1.5 pl-2">
      <button
        type="button"
        onClick={onJump}
        data-lit={lit}
        aria-label="Open a session (Alt+G)"
        className={`${css.jump} focus-inset flex h-8 min-w-0 flex-1 items-center gap-1.5 rounded-[6px] bg-app-field pr-1.5 pl-2.5 text-left shadow-[0_0_0_1px_var(--app-edge)]`}
      >
        <Icon of={Search} className="text-app-muted" />
        <span className="min-w-0 flex-1 truncate text-[13px] text-app-muted">Jump to a tab</span>
      </button>
      <ChromeIcon of={History} label="Your sessions" />
      <ChromeIcon of={Settings} label="Settings" />
    </div>
  );
}

// ---------- the pane ----------

// The pane's header, on the island with no line under it: the logo of
// what the tab runs, the trail "folder / tab", the path, the state when it
// says something (a running tab says nothing, and a sleeping one leaves it
// to the bar at the foot of its pane), and the buttons: sleep while the
// tab is awake, and more.
export function PaneHeader({ def, st, compact, swap }: { def: TabDef; st: TabState; compact: boolean; swap: string }) {
  const shows = st.status === "working" || st.status === "waiting";
  return (
    <header className={`flex flex-none items-center gap-3 pr-2 pl-4 ${compact ? "h-10" : "h-11"}`}>
      {/* Keyed by tab, so the title cross-fades with the pane below it. */}
      <span key={def.id} className={`${swap} flex min-w-0 items-center gap-2.5`}>
        <span className="flex min-w-0 items-center gap-1.5 text-[14px] leading-5">
          <AgentGlyph agent={def.agent} className="mr-0.5 text-app-secondary" />
          {def.folder && (
            <>
              <span className="flex-none text-app-muted">{def.folder}</span>
              <span aria-hidden className="flex-none text-app-muted">
                /
              </span>
            </>
          )}
          <span className="truncate font-medium text-app-fg">{def.name}</span>
        </span>
        <span className={`truncate text-[13px] text-app-muted ${compact ? "max-[429px]:hidden" : ""}`}>{def.path}</span>
        {shows && (
          <span className={`flex flex-none items-center gap-1.5 text-[13px] ${st.status === "waiting" ? "text-app-warn" : "text-app-secondary"}`}>
            <Mark status={st.status} />
            {stateWord[st.status]}
          </span>
        )}
      </span>
      {!compact && (
        <span aria-hidden className="ml-auto flex flex-none items-center gap-0.5">
          {st.status !== "asleep" && <ChromeIcon of={Moon} label="Sleep" />}
          <ChromeIcon of={Ellipsis} label="More" />
        </span>
      )}
    </header>
  );
}

function Caret() {
  return <span aria-hidden className="caret ml-px inline-block h-[1.05em] w-[0.55em] translate-y-[2px] bg-app-fg/75" />;
}

function TermLine({ line, def, live, last, draft }: { line: Line; def: TabDef; live: boolean; last: boolean; draft: string }) {
  switch (line.k) {
    case "you":
      return (
        <p className="my-1 truncate rounded-[4px] bg-app-fg/[0.06] px-2 text-app-fg">
          <span className="text-app-muted">&gt; </span>
          {line.t}
        </p>
      );
    case "agent":
      return (
        <p className="truncate text-app-fg">
          <span className="text-app-fg/80">● </span>
          {line.t}
        </p>
      );
    case "tool": {
      const [name, rest] = line.t.split("(");
      return (
        <p className="truncate text-app-fg">
          <span className="text-app-ok">● </span>
          <span className="font-semibold">{name}</span>
          <span className="text-app-muted">({rest}</span>
        </p>
      );
    }
    case "out":
      return <p className="truncate pl-[2ch] text-app-muted">└ {line.t}</p>;
    case "more":
      // The bullet isn't a monospace glyph, so the indent is an unseen one.
      return (
        <p className="truncate text-app-fg">
          <span className="invisible">● </span>
          {line.t}
        </p>
      );
    // A diff's lines, tinted as the agent's own diff is, under its output.
    case "add":
    case "del":
      return (
        <p
          className={`ml-[4ch] overflow-hidden px-1 text-ellipsis whitespace-pre text-app-fg ${line.k === "add" ? "bg-app-ok/[0.14]" : "bg-app-danger/[0.14]"}`}
        >
          <span className={line.k === "add" ? "text-app-ok" : "text-app-danger"}>{line.k === "add" ? "+ " : "- "}</span>
          {line.t}
        </p>
      );
    case "spin":
      return (
        <p className="mt-1 truncate text-app-muted">
          <Braille active={live} className="text-app-working" /> {line.t}
        </p>
      );
    case "cmd":
      return (
        <p className="mb-2 truncate">
          <span className="text-app-muted">{def.path} $ </span>
          <span className="text-app-fg">{line.t}</span>
        </p>
      );
    case "prompt":
      // A prompt you have already answered scrolls away with the reply.
      if (!last) return null;
      if (def.agent === "shell")
        return (
          <p className="text-app-fg">
            <span className="text-app-muted">{def.path} $</span> {draft}
            <Caret />
          </p>
        );
      return (
        <div className="mt-3 rounded-[6px] px-3 py-1.5 text-app-fg shadow-[inset_0_0_0_1px_var(--app-border)]">
          <span className="text-app-muted">&gt;</span> {draft}
          <Caret />
        </div>
      );
  }
}

// What the terminal shows for a tab: the resume command if it just woke,
// then its lines so far. Lines that were already there when it mounted
// (switching tabs) appear at once; new ones slide in.
export function Terminal({
  def,
  st,
  live,
  fresh,
  reduce,
  compact = false,
}: {
  def: TabDef;
  st: TabState;
  live: boolean;
  fresh: boolean;
  reduce: boolean;
  /** The phone's short pane: smaller text, and pinned to the newest line
      the way a terminal scrolls. */
  compact?: boolean;
}) {
  const cmd = st.resumed ? resumeLine(def.agent, def.path, def.session) : null;
  const lines: Line[] = [...(cmd ? [{ k: "cmd", t: cmd } as Line] : []), ...def.lines.slice(0, st.shown)];
  const working = st.status === "working" && lines[lines.length - 1]?.k !== "spin";
  if (working) lines.push({ k: "spin", t: st.resumed && st.shown < def.lines.length ? "Resuming" : "Working" });
  const [atMount] = useState(() => (fresh ? 0 : lines.length));
  const items = lines.map((l, i) => (
    <div key={working && i === lines.length - 1 ? "tail" : `${l.k}-${i}`} className={i >= atMount ? css.lineIn : undefined}>
      <TermLine line={l} def={def} live={live} last={i >= lines.length - (working ? 2 : 1)} draft={st.draft ?? ""} />
    </div>
  ));
  const swap = reduce ? css.fadeIn : css.swap;
  if (!compact)
    return <div className={`${swap} min-h-0 flex-1 overflow-hidden px-4 pt-1 pb-3 font-term text-[12.5px] leading-[1.7]`}>{items}</div>;
  // The short pane keeps the resume line at the top (it is what waking
  // means) and the rest under it, pinned to the newest line.
  return (
    <div className={`${swap} flex min-h-0 flex-1 flex-col px-4 pt-0.5 pb-3 font-term text-[12px] leading-[1.7]`}>
      {cmd && <div className="flex-none">{items[0]}</div>}
      <PinnedToEnd count={lines.length} draft={st.draft ?? ""}>
        {cmd ? items.slice(1) : items}
      </PinnedToEnd>
    </div>
  );
}

function PinnedToEnd({ count, draft, children }: { count: number; draft: string; children: React.ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = box.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [count, draft]);
  return (
    <div ref={box} className="min-h-0 flex-1 overflow-hidden">
      {children}
    </div>
  );
}

// A sleeping tab: its last screen, dimmed but readable, and one bar at the
// foot of the pane that says "Asleep" and holds Wake and Close Tab.
export function AsleepPane({ def, compact }: { def: TabDef; compact: boolean }) {
  return (
    <div className={`${css.fadeIn} relative flex min-h-0 flex-1 flex-col overflow-hidden`}>
      <div aria-hidden className={`min-h-0 flex-1 overflow-hidden px-4 pt-1 font-term leading-[1.7] opacity-60 ${compact ? "text-[12px]" : "text-[12.5px]"}`}>
        {def.lines
          .filter((l) => l.k !== "prompt")
          .map((l, i) => (
            <p key={i} className="truncate text-app-muted">
              {l.k === "you" ? "> " : l.k === "out" ? "  └ " : l.k === "add" ? "    + " : l.k === "del" ? "    - " : l.k === "more" ? "  " : "● "}
              {l.t}
            </p>
          ))}
      </div>
      <div className="flex flex-none justify-center px-3 pb-3">
        <div className={`flex w-full max-w-[480px] items-center gap-2 rounded-[12px] py-1.5 pr-1.5 pl-4 ${LAYER}`}>
          <p className="min-w-0 flex-1 truncate text-[13px] text-app-secondary">Asleep</p>
          {/* The focused pane's buttons name their keys, as the app's do. */}
          <span className="flex h-7 flex-none items-center gap-2 rounded-[6px] bg-app-accent px-3 text-[13px] font-medium text-app-bg">
            Wake
            {!compact && <span className="text-[12px] font-normal opacity-70">Enter</span>}
          </span>
          <span className="flex h-7 flex-none items-center gap-2 rounded-[6px] px-3 text-[13px] text-app-secondary">
            Close Tab
            {!compact && <AppKeys keys="alt+w" />}
          </span>
        </div>
      </div>
    </div>
  );
}

// ---------- overlays ----------

// The session picker (alt+g): a palette a tenth of the way down the window,
// over a dimmed window, its search row 48 px and its rows 40, the row the
// keys are on lifted in a quiet grey. Each session has its logo, title,
// folder and age, or "In a tab" when a tab has it; the foot counts them and
// names the keys for what the list does.
export function Picker({
  open,
  q,
  hi,
  user,
  inputRef,
  onQuery,
  onKey,
  onPick,
  onBlur,
  onHi,
}: {
  open: boolean;
  q: string;
  hi: number;
  user: boolean;
  inputRef: React.RefObject<HTMLInputElement | null>;
  onQuery: (q: string) => void;
  onKey: (e: React.KeyboardEvent<HTMLInputElement>) => void;
  onPick: (s: DiskSession) => void;
  onBlur: () => void;
  /** The mouse moved over a row: the highlight follows it. */
  onHi: (i: number) => void;
}) {
  const list = matchSessions(q);
  return (
    <div
      data-open={open}
      inert={!open}
      className={`${css.picker} absolute top-[10%] right-0 left-0 z-10 mx-auto w-[min(600px,calc(100%-48px))]`}
    >
      <div className={`overflow-hidden rounded-[12px] ${LAYER}`}>
        <label className="flex h-12 items-center gap-2.5 px-4">
          <Icon of={Search} className="text-app-muted" />
          <input
            ref={inputRef}
            value={q}
            readOnly={!user}
            tabIndex={user ? 0 : -1}
            onChange={(e) => onQuery(e.target.value)}
            onKeyDown={onKey}
            onBlur={onBlur}
            placeholder="Search by title or folder, or filter like agent:codex"
            role="combobox"
            aria-expanded={open}
            aria-controls="hero-picker-list"
            aria-activedescendant={list[hi] ? `hero-pick-${hi}` : undefined}
            aria-label="Search every session"
            spellCheck={false}
            autoComplete="off"
            className="h-full min-w-0 flex-1 bg-transparent text-[15px] text-app-fg outline-none placeholder:text-app-muted"
          />
          <span className="flex h-6 flex-none items-center rounded-full bg-app-fg/[0.07] px-2.5 text-[12px] text-app-secondary">Titles</span>
        </label>
        <div className="h-px bg-app-line" />
        <ul id="hero-picker-list" role="listbox" aria-label="sessions" className="relative p-1.5">
          {/* One highlight that slides between rows instead of each row
              lighting on its own: the eye follows it. */}
          <li
            aria-hidden
            role="presentation"
            data-on={list.length > 0}
            className={`${css.hi} pointer-events-none absolute top-1.5 right-1.5 left-1.5 h-10 rounded-[6px]`}
            style={{ transform: `translateY(${Math.min(hi, Math.max(0, list.length - 1)) * 40}px)` }}
          />
          {list.length === 0 && (
            <li className="flex h-10 items-center px-3 text-[13px] text-app-muted">No title or folder has &ldquo;{q.trim()}&rdquo;</li>
          )}
          {list.map((s, i) => (
            <li
              key={s.session}
              id={`hero-pick-${i}`}
              role="option"
              aria-selected={i === hi}
              onMouseDown={(e) => e.preventDefault()}
              onClick={() => onPick(s)}
              onPointerMove={(e) => e.pointerType === "mouse" && user && i !== hi && onHi(i)}
              className="relative flex h-10 cursor-default items-center gap-2.5 rounded-[6px] px-3"
            >
              <AgentGlyph agent={s.agent} className="text-app-secondary" />
              <span className="min-w-0 truncate text-[14px] text-app-fg">{s.title}</span>
              <span className="ml-auto flex-none text-[13px] text-app-muted">~/Coding/{s.folder}</span>
              {s.tab ? (
                <span className="flex h-5 flex-none items-center rounded-full bg-app-fg/[0.07] px-2 text-[12px] text-app-secondary">In a tab</span>
              ) : (
                <span className="w-7 flex-none text-right text-[12px] tabular-nums text-app-muted">{s.when}</span>
              )}
            </li>
          ))}
        </ul>
        <div className="flex h-10 items-center gap-4 border-t border-app-line px-4 text-[12px] text-app-muted">
          <span className="tabular-nums">
            {list.length} {list.length === 1 ? "session" : "sessions"}
          </span>
          <span className="ml-auto flex items-center gap-1.5">
            <AppKeys keys="enter" /> Open
          </span>
          <span className="flex items-center gap-1.5">
            <AppKeys keys="tab" /> Inside
          </span>
          <span className="flex items-center gap-1.5">
            <AppKeys keys="alt+shift+g" /> Library
          </span>
        </div>
      </div>
    </div>
  );
}

// The usage popover (alt+l, the header's count or the meter), rising from
// the meter at the sidebar's foot: a section per account, named for its
// agent and account with its plan as a tag, one line per limit (its name,
// a bar, the figure and the time to its reset) and where the figures came
// from; Refresh and Last 7 Days at its foot. Bars stay grey until 80%,
// then amber, and red from 95. Example figures, as everything in this
// window is.
export const LIMITS = [
  {
    agent: "claude",
    account: "Claude",
    name: "default",
    plan: "Max plan",
    note: "Updated 1 minute ago from a Claude tab",
    rows: [
      { name: "5-hour", used: 42, left: "2h 18m" },
      { name: "Weekly", used: 61, left: "3d 4h" },
    ],
  },
  {
    agent: "codex",
    account: "Codex",
    name: "default",
    plan: "Plus plan",
    note: "Updated 6 minutes ago from Codex's last turn",
    rows: [
      { name: "5-hour", used: 18, left: "4h 2m" },
      { name: "Weekly", used: 83, left: "1d 9h" },
    ],
  },
] as const;

export function barColor(used: number) {
  return used >= 95 ? "bg-app-danger" : used >= 80 ? "bg-app-warn" : "bg-app-muted";
}

export function LimitLine({ name, used, left, grow = true }: { name: string; used: number; left: string; grow?: boolean }) {
  return (
    <div className="flex h-6 items-center gap-2 text-[13px]">
      <span className="w-[56px] flex-none truncate text-app-secondary">{name}</span>
      <span className="h-1.5 min-w-0 flex-1 overflow-hidden rounded-full bg-app-track">
        <span
          className={`${css.bar} block h-full origin-left rounded-full ${barColor(used)}`}
          style={{ transform: `scaleX(${grow ? used / 100 : 0})` }}
        />
      </span>
      <span className={`w-9 flex-none text-right font-medium tabular-nums ${figureTone(used)}`}>{used}%</span>
      <span className="w-[52px] flex-none text-right tabular-nums text-app-muted">{left}</span>
    </div>
  );
}

// A section's heading: the agent's logo, its name, the account after a
// "·", and the plan as a quiet tag.
export function AccountHead({ agent, account, name, plan }: { agent: "claude" | "codex"; account: string; name: string; plan?: string }) {
  return (
    <div className="flex items-center gap-2">
      <AgentGlyph agent={agent} />
      <span className="text-[13px] font-medium text-app-fg">{account}</span>
      <span className="-ml-1 text-[13px] text-app-muted">· {name}</span>
      {plan && <span className="ml-auto flex h-5 items-center rounded-full bg-app-fg/[0.07] px-2 text-[11.5px] text-app-secondary">{plan}</span>}
    </div>
  );
}

export const USAGE_ID = "hero-usage";

export function UsagePopover({ open, bottom }: { open: boolean; bottom: number }) {
  return (
    <div
      id={USAGE_ID}
      data-open={open}
      inert={!open}
      aria-hidden={!open}
      role="group"
      aria-label="Plan Usage"
      className={`${css.popover} absolute left-2 z-20 w-[332px] max-w-[calc(100%-16px)] rounded-[8px] ${LAYER}`}
      style={{ bottom }}
    >
      {LIMITS.map((a, k) => (
        <div key={a.account} className={`px-3 pt-3 pb-2.5 ${k ? "border-t border-app-line" : ""}`}>
          <AccountHead agent={a.agent} account={a.account} name={a.name} plan={a.plan} />
          <div className="mt-1.5">
            {a.rows.map((r) => (
              <LimitLine key={r.name} {...r} grow={open} />
            ))}
          </div>
          <p className="mt-1 text-[12px] text-app-muted">{a.note}</p>
        </div>
      ))}
      <div className="flex h-9 items-center justify-end gap-4 border-t border-app-line px-3 text-[12px] text-app-secondary">
        <span>Refresh</span>
        <span>Last 7 Days</span>
      </div>
    </div>
  );
}

// Toasts pile up in one stack above the sidebar's foot, the newest in front
// and older ones peeking out 8 px above it, a step further back each. As in
// the app, nothing on the line is a close button: the app shows one on a
// toast's corner only under the pointer, which this demo never puts there.
export type Toast = { id: string; text: string; more?: string; action?: string; icon: "sleep" | "copy" };

export function Toasts({ toasts, bottom }: { toasts: Toast[]; bottom: number }) {
  const n = toasts.length;
  // Each one behind is as tall as the one in front, so its edge peeks out
  // above it however many lines either has.
  const tall = toasts[n - 1]?.more ? 68 : 44;
  return (
    <div aria-live="polite" className="pointer-events-none absolute left-1.5 z-[8] w-[340px] max-w-[calc(100%-12px)]" style={{ bottom }}>
      {toasts.map((t, i) => {
        const back = n - 1 - i;
        return (
          <div
            key={t.id}
            className={`${css.toast} absolute inset-x-0 bottom-0 flex items-start gap-3 rounded-[12px] p-3 ${LAYER}`}
            style={
              {
                "--y": `${-back * 8}px`,
                "--s": 1 - back * 0.05,
                "--o": back ? 0.82 : 1,
                height: tall,
                zIndex: 10 - back,
              } as React.CSSProperties
            }
          >
            <span className="flex h-5 items-center text-app-muted">
              <Icon of={t.icon === "sleep" ? Moon : Copy} />
            </span>
            <span className={`min-w-0 flex-1 ${back ? "invisible" : ""}`}>
              <span className="block truncate text-[14px] leading-5 text-app-fg">{t.text}</span>
              {t.more && <span className="block truncate text-[13px] leading-5 text-app-muted">{t.more}</span>}
            </span>
            {t.action && !back && (
              <span className="flex h-6 flex-none items-center rounded-[6px] bg-app-fg/[0.08] px-2.5 text-[13px] font-medium text-app-fg">
                {t.action}
              </span>
            )}
          </div>
        );
      })}
    </div>
  );
}

export type PointerState = { x: number; y: number; on: boolean; clicks: number; jump: boolean };

// A soft pointer that plays the demo. `jump` places it without gliding
// (while it is still invisible).
export function FakePointer({ x, y, on, clicks, jump }: PointerState) {
  return (
    <div
      aria-hidden
      data-on={on}
      // On a touch screen a pointer reads as a mouse you don't have.
      className={`${css.pointer} pointer-coarse:hidden`}
      style={{
        transform: `translate3d(${x}px, ${y}px, 0)`,
        transition: jump ? "opacity 300ms var(--ease-wake)" : undefined,
      }}
    >
      {/* Arrives a little small and grows into place; leaves the same way. */}
      <span className={`${css.pointerBody} absolute inset-0`}>
        <span key={`p${clicks}`} className={`absolute inset-0 ${clicks ? css.press : ""}`}>
          <span className={css.ring} />
        </span>
      </span>
      {clicks > 0 && <span key={`r${clicks}`} className={css.ripple} />}
    </div>
  );
}
