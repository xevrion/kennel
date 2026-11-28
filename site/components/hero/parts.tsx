"use client";

import { forwardRef, useLayoutEffect, useRef, useState } from "react";
import {
  ChevronDown,
  Code,
  Copy,
  Ellipsis,
  FolderPlus,
  History,
  Inbox,
  Keyboard,
  Moon,
  PanelLeftClose,
  Plus,
  Search,
  Settings,
  X,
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
// toasts.rs): one-line rows 36 px tall with 14 px names, a status mark only
// when it says something, the pane as an island with its "folder / tab"
// trail, and overlays as layers over a dimmed window.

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
function ChromeIcon({ of, label }: { of: LucideIcon; label: string }) {
  return (
    <span aria-hidden title={label} className="flex size-7 flex-none items-center justify-center rounded-[6px] text-app-muted">
      <Icon of={of} />
    </span>
  );
}

// ---------- the sidebar ----------

// The header: the wordmark, the count that leads with what most wants you
// (it opens the usage popover, as alt+l does), and the inbox, new folder,
// new tab and hide buttons.
export function SidebarHeader({
  waiting,
  working,
  awake,
  compact,
  countLit,
  onCount,
}: {
  waiting: number;
  working: number;
  awake: number;
  compact: boolean;
  countLit: boolean;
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
          className={`${css.ghost} focus-inset relative ml-1 flex h-7 items-center rounded-[6px] px-2 text-[13px] font-medium ${tone} pointer-coarse:before:absolute pointer-coarse:before:-inset-y-2 pointer-coarse:before:inset-x-0 pointer-coarse:before:content-['']`}
        >
          {count}
        </button>
      ) : (
        <span className={`ml-1 flex h-7 items-center px-2 text-[13px] font-medium ${tone}`}>{count}</span>
      )}
      <span className="flex-1" />
      <ChromeIcon of={Inbox} label="Inbox" />
      {!compact && <ChromeIcon of={FolderPlus} label="New folder" />}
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
  /** The list mixes programs, so each row's provider mark tells them apart. */
  mixed: boolean;
  /** How long it has worked or waited, at the row's end. */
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
// and a sleeping tab's name goes quiet instead. The end of the line has
// the timer, a dot for uncommitted changes, and the provider mark, whose
// place a finished turn you haven't seen takes.
export const Row = forwardRef<HTMLButtonElement, RowProps>(function Row(
  { def, st, selected, indent, n, added, mixed, timer, tall, onHover, onLeave, onFocus, onClick },
  ref,
) {
  const asleep = st.status === "asleep";
  const shows = st.status === "working" || st.status === "waiting";
  const waiting = st.status === "waiting";
  return (
    <div className={added ? css.added : css.enter} style={{ "--n": n } as React.CSSProperties}>
      <button
        ref={ref}
        type="button"
        aria-current={selected ? "true" : undefined}
        aria-label={`${def.name}, ${stateWord[st.status].toLowerCase()}${st.unseen ? ", finished" : ""}${asleep ? ", click to wake" : ""}`}
        onPointerEnter={(e) => e.pointerType === "mouse" && onHover()}
        onPointerLeave={(e) => e.pointerType === "mouse" && onLeave()}
        onFocus={onFocus}
        onClick={onClick}
        data-wash={waiting && !selected}
        className={`${css.row} focus-inset relative flex w-full items-center gap-2 rounded-[6px] pr-2.5 text-left ${
          tall ? "h-11" : "h-9"
        } ${indent ? "pl-[26px]" : "pl-3"}`}
      >
        <span className="flex w-3 flex-none items-center justify-center">{shows && <Mark status={st.status} />}</span>
        <span className={`${css.rowName} min-w-0 flex-1 truncate text-[14px] leading-5`} data-asleep={asleep}>
          {def.name}
        </span>
        {timer && <span className="flex-none text-[12px] tabular-nums text-app-muted">{timer}</span>}
        {def.changes && !asleep && (
          <span aria-hidden title="Uncommitted changes" className="size-[5px] flex-none rounded-full bg-app-muted" />
        )}
        {st.unseen ? (
          <UnseenPip />
        ) : (
          mixed && <AgentGlyph agent={def.agent} className={asleep ? "text-app-asleep" : "text-app-muted"} />
        )}
      </button>
    </div>
  );
});

// The foot of the sidebar: the jump field (what opens the quick switcher),
// then your sessions, settings and all keys. In the hero the field opens
// the session picker, the palette alt+g brings up.
export function SidebarFooter({ lit, onJump }: { lit: boolean; onJump?: () => void }) {
  return (
    <div className="flex h-12 flex-none items-center gap-1 pr-1.5 pl-2">
      <button
        type="button"
        onClick={onJump}
        data-lit={lit}
        aria-label="Open a session (alt+g)"
        className={`${css.jump} focus-inset flex h-8 min-w-0 flex-1 items-center gap-1.5 rounded-[6px] bg-app-field pr-1.5 pl-2.5 text-left shadow-[0_0_0_1px_var(--app-edge)]`}
      >
        <Icon of={Search} className="text-app-muted" />
        <span className="min-w-0 flex-1 truncate text-[13px] text-app-muted">Jump to a tab</span>
      </button>
      <ChromeIcon of={History} label="Your sessions" />
      <ChromeIcon of={Settings} label="Settings" />
      <ChromeIcon of={Keyboard} label="All keys" />
    </div>
  );
}

// ---------- the pane ----------

// The pane's header, on the island with no line under it: the trail
// "folder / tab", the path in mono, the state, and the buttons (open in
// editor, sleep, more).
export function PaneHeader({ def, st, compact, swap }: { def: TabDef; st: TabState; compact: boolean; swap: string }) {
  const shows = st.status === "working" || st.status === "waiting" || st.status === "asleep";
  return (
    <header className={`flex flex-none items-center gap-3 pr-2 pl-4 ${compact ? "h-10" : "h-11"}`}>
      {/* Keyed by tab, so the title cross-fades with the pane below it. */}
      <span key={def.id} className={`${swap} flex min-w-0 items-center gap-2.5`}>
        <span className="flex min-w-0 items-center gap-1.5 text-[14px] leading-5">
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
        <span className={`truncate font-term text-[12.5px] text-app-muted ${compact ? "max-[429px]:hidden" : ""}`}>{def.path}</span>
        {shows && (
          <span className={`flex flex-none items-center gap-1.5 text-[13px] ${st.status === "waiting" ? "text-app-warn" : "text-app-muted"}`}>
            {st.status !== "asleep" && <Mark status={st.status} />}
            {stateWord[st.status]}
          </span>
        )}
      </span>
      {!compact && (
        <span aria-hidden className="ml-auto flex flex-none items-center gap-0.5">
          <ChromeIcon of={Code} label="Open in editor" />
          <ChromeIcon of={Moon} label="Sleep" />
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

// A sleeping tab: its last screen, dimmed, behind its card ("Asleep" and
// the Wake button with its key).
export function AsleepPane({ def, compact }: { def: TabDef; compact: boolean }) {
  return (
    <div className={`${css.fadeIn} relative min-h-0 flex-1 overflow-hidden`}>
      <div aria-hidden className="px-4 pt-1 font-term text-[12.5px] leading-[1.7] opacity-35">
        {def.lines
          .filter((l) => l.k !== "prompt")
          .map((l, i) => (
            <p key={i} className="truncate text-app-muted">
              {l.k === "you" ? "> " : l.k === "out" ? "  └ " : l.k === "add" ? "    + " : l.k === "del" ? "    - " : l.k === "more" ? "  " : "● "}
              {l.t}
            </p>
          ))}
      </div>
      <div className="absolute inset-0 flex items-center justify-center p-4">
        <div className={`flex flex-col items-center gap-3 rounded-[12px] px-6 py-4 text-center ${LAYER}`}>
          <p className="text-[13px] text-app-muted">Asleep, using no memory</p>
          <span className="flex h-9 items-center gap-2 rounded-[6px] bg-app-fg px-4 text-[13px] font-medium text-app-bg">
            Wake
            {!compact && <span className="text-[12px] font-normal opacity-70">enter</span>}
          </span>
        </div>
      </div>
    </div>
  );
}

// ---------- overlays ----------

// The session picker (alt+g): a palette a tenth of the way down the window,
// over a dimmed window, its search row 48 px and its rows 40, the accent bar
// on the row the keys are on.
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
            placeholder="Search sessions"
            role="combobox"
            aria-expanded={open}
            aria-controls="hero-picker-list"
            aria-activedescendant={list[hi] ? `hero-pick-${hi}` : undefined}
            aria-label="search every session"
            spellCheck={false}
            autoComplete="off"
            className="h-full min-w-0 flex-1 bg-transparent text-[15px] text-app-fg outline-none placeholder:text-app-muted"
          />
          <span className="text-[12px] tabular-nums text-app-muted">{list.length} found</span>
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
          >
            <span className="absolute top-2.5 bottom-2.5 left-0 w-[3px] rounded-full bg-app-accent" />
          </li>
          {list.length === 0 && (
            <li className="flex h-10 items-center px-3 text-[13px] text-app-muted">No session matches &ldquo;{q.trim()}&rdquo;</li>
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
              <AgentGlyph agent={s.agent} className="text-app-muted" />
              <span className="truncate text-[14px] text-app-fg">{s.title}</span>
              <span className="flex-none font-term text-[12px] text-app-muted">~/{s.folder}</span>
              <span className="ml-auto flex-none text-[12px] text-app-muted">{s.tab ? "Open" : s.when}</span>
            </li>
          ))}
        </ul>
        <div className="flex h-10 items-center gap-4 border-t border-app-line px-4 text-[12px] text-app-muted">
          <span className="flex items-center gap-1.5">
            <AppKeys keys="enter" /> open
          </span>
          <span className="flex items-center gap-1.5">
            <AppKeys keys="tab" /> search inside
          </span>
          <span className="ml-auto flex items-center gap-1.5">
            <AppKeys keys="esc" /> close
          </span>
        </div>
      </div>
    </div>
  );
}

// The usage popover (alt+l, or the header's count): per account, one line
// per limit with its name, a short thick bar, the figure and the time to
// its reset. The bar is the accent until 80%, amber from there, red at 95.
// Example figures, as everything in this window is.
export const LIMITS = [
  {
    account: "Claude",
    plan: "Max plan",
    note: "As of 1 min ago, from a claude tab's last answer",
    rows: [
      { name: "5h", used: 42, left: "2h 18m" },
      { name: "Weekly", used: 61, left: "3d 4h" },
    ],
  },
  {
    account: "Codex",
    plan: "Plus plan",
    note: "As of 6 min ago, from codex's last turn",
    rows: [
      { name: "5h", used: 18, left: "4h 2m" },
      { name: "Weekly", used: 83, left: "1d 9h" },
    ],
  },
] as const;

export function barColor(used: number) {
  return used >= 95 ? "bg-app-danger" : used >= 80 ? "bg-app-warn" : "bg-app-accent";
}

export function LimitLine({ name, used, left, grow = true }: { name: string; used: number; left: string; grow?: boolean }) {
  return (
    <div className="flex h-6 items-center gap-2 text-[13px]">
      <span className="w-[56px] flex-none truncate text-app-muted">{name}</span>
      <span className="h-1.5 min-w-0 flex-1 overflow-hidden rounded-full bg-app-track">
        <span
          className={`${css.bar} block h-full origin-left rounded-full ${barColor(used)}`}
          style={{ transform: `scaleX(${grow ? used / 100 : 0})` }}
        />
      </span>
      <span className={`w-9 flex-none text-right font-medium tabular-nums ${used >= 80 ? "text-app-warn" : "text-app-fg"}`}>{used}%</span>
      <span className="w-[52px] flex-none text-right tabular-nums text-app-muted">{left}</span>
    </div>
  );
}

export function UsagePopover({ open }: { open: boolean }) {
  return (
    <div
      data-open={open}
      inert={!open}
      aria-hidden={!open}
      className={`${css.popover} absolute top-[42px] left-3 z-20 w-[332px] max-w-[calc(100%-24px)] rounded-[8px] p-3 ${LAYER}`}
    >
      {LIMITS.map((a, k) => (
        <div key={a.account} className={k ? "mt-3 border-t border-app-line pt-3" : ""}>
          <div className="flex items-baseline gap-2">
            <span className="text-[13px] font-medium text-app-fg">{a.account}</span>
            <span className="text-[12px] text-app-muted">{a.plan}</span>
          </div>
          <div className="mt-1.5">
            {a.rows.map((r) => (
              <LimitLine key={r.name} {...r} grow={open} />
            ))}
          </div>
          <p className="mt-1 truncate text-[12px] text-app-muted">{a.note}</p>
        </div>
      ))}
    </div>
  );
}

// Toasts pile up in one stack above the sidebar's foot, the newest in front
// and older ones peeking out 8 px above it, a step further back each.
export type Toast = { id: string; text: string; more?: string; action?: string; icon: "sleep" | "copy" };

export function Toasts({ toasts, bottom }: { toasts: Toast[]; bottom: number }) {
  const n = toasts.length;
  // Each one behind is as tall as the one in front, so its edge peeks out
  // above it however many lines either has.
  const tall = toasts[n - 1]?.more ? 68 : 44;
  return (
    <div aria-live="polite" className="pointer-events-none absolute inset-x-1.5 z-[8]" style={{ bottom }}>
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
            {!back && (
              <span className="flex h-5 items-center text-app-muted">
                <Icon of={X} size={ICON_SM} />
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
