"use client";

import { forwardRef, useLayoutEffect, useRef, useState } from "react";
import { ChevronDown, Folder, GitBranch, Search } from "lucide-react";
import { Keys } from "@/components/ui/keys";
import { AgentGlyph, Braille, StatusMark, statusLabel, type Status } from "@/components/ui/marks";
import { matchSessions, resumeLine, type DiskSession, type Line, type TabDef } from "./data";
import css from "./styles";

/** `draft` is what is typed into the tab's prompt and not sent yet. */
export type TabState = { status: Status; mb: number; shown: number; resumed: boolean; draft?: string };

// A status mark that wakes (scale 0.2 to 1, 220 ms) or falls asleep (a slow
// fade) whenever its state changes.
export function Mark({ status, size = "sm" }: { status: Status; size?: "sm" | "md" }) {
  return (
    <span key={status} className={status === "asleep" ? css.markSleep : css.markWake}>
      <StatusMark status={status} size={size} label={false} halo={status === "waiting"} />
    </span>
  );
}

export function FolderHead({ name, count }: { name: string; count: number }) {
  return (
    <div className="flex h-8 items-center gap-1.5 px-1.5 text-[12.5px] text-app-muted">
      <ChevronDown className="size-3 opacity-70" strokeWidth={1.75} aria-hidden />
      <Folder className="size-3.5 opacity-80" strokeWidth={1.5} aria-hidden />
      <span>{name}</span>
      <span className="ml-auto pr-1.5 font-term text-[11px] tabular-nums opacity-70">{count}</span>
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
  onHover: () => void;
  onLeave: () => void;
  onFocus: () => void;
  onClick: () => void;
};

export const Row = forwardRef<HTMLButtonElement, RowProps>(function Row(
  { def, st, selected, indent, n, added, onHover, onLeave, onFocus, onClick },
  ref,
) {
  const asleep = st.status === "asleep";
  return (
    <div className={added ? css.added : css.enter} style={{ "--n": n } as React.CSSProperties}>
    <button
      ref={ref}
      type="button"
      aria-current={selected ? "true" : undefined}
      aria-label={`${def.name}, ${statusLabel[st.status]}${asleep ? ", click to wake" : ""}`}
      onPointerEnter={(e) => e.pointerType === "mouse" && onHover()}
      onPointerLeave={(e) => e.pointerType === "mouse" && onLeave()}
      onFocus={onFocus}
      onClick={onClick}
      className={`${css.row} focus-inset relative flex h-12 w-full items-center gap-2.5 rounded-[8px] pr-2.5 text-left ${
        indent ? "pl-[22px]" : "pl-2.5"
      }`}
    >
      <span
        aria-hidden
        data-on={selected}
        className={`${css.bar} absolute top-3 bottom-3 left-0 w-[2px] rounded-full bg-lamp`}
      />
      <span data-asleep={asleep} className={`${css.rowBody} flex min-w-0 flex-1 items-start gap-2.5`}>
        <span className="mt-[4px] flex size-2.5 flex-none items-center justify-center">
          <Mark status={st.status} />
        </span>
        <span className="min-w-0 flex-1">
          {/* One weight whether selected or not, so a name never reflows
              as the selection moves; the row's fill says which is open. */}
          <span className="block truncate font-sans text-[13px] leading-[18px] text-app-fg">{def.name}</span>
          <span className="flex items-center gap-1 font-term text-[11px] leading-4 text-app-muted">
            {def.branch && <GitBranch className="size-[11px] flex-none opacity-80" strokeWidth={1.5} aria-hidden />}
            <span className="truncate">
              {def.branch ? `${def.branch} ` : ""}
              {def.path}
            </span>
          </span>
        </span>
        {/* The glyph centres on the name's line (18 px), the MB sits on the
            path's line, as in the app. */}
        <span className="flex h-[34px] flex-none flex-col items-end justify-between pt-[3px]">
          <AgentGlyph agent={def.agent} className="size-3 text-app-muted" />
          <span
            data-gone={asleep && st.mb === 0}
            className={`${css.mb} font-term text-[10.5px] leading-4 tabular-nums text-app-muted`}
          >
            {st.mb} MB
          </span>
        </span>
      </span>
    </button>
    </div>
  );
});

export function Foot({
  icon,
  label,
  keys,
  lit = false,
  onClick,
}: {
  icon: React.ReactNode;
  label: string;
  keys: string;
  lit?: boolean;
  onClick?: () => void;
}) {
  const inner = (
    <>
      <span className="opacity-80">{icon}</span>
      <span>{label}</span>
      <span className={`${css.keys} ml-auto`} data-lit={lit}>
        <Keys keys={keys} />
      </span>
    </>
  );
  const cls = "flex h-8 w-full items-center gap-2 rounded-[8px] px-2 text-left font-sans text-[12.5px] text-app-muted";
  if (onClick)
    return (
      // Under a finger the hit area reaches into the rows above and below,
      // which are only words: 44px, without moving a pixel.
      <button
        type="button"
        onClick={onClick}
        className={`${css.row} focus-inset relative pointer-coarse:before:absolute pointer-coarse:before:inset-x-0 pointer-coarse:before:-inset-y-2.5 pointer-coarse:before:content-[''] ${cls}`}
      >
        {inner}
      </button>
    );
  return <div className={cls}>{inner}</div>;
}

function Caret() {
  return <span aria-hidden className="caret ml-px inline-block h-[1.05em] w-[0.55em] translate-y-[2px] bg-app-fg/75" />;
}

function TermLine({
  line,
  def,
  live,
  last,
  draft,
}: {
  line: Line;
  def: TabDef;
  live: boolean;
  last: boolean;
  draft: string;
}) {
  switch (line.k) {
    case "you":
      return (
        <p className="my-1 truncate rounded-[4px] bg-white/[0.045] px-2 text-app-fg">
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
          <span className="text-pilot">● </span>
          <span className="font-semibold">{name}</span>
          <span className="text-app-muted">({rest}</span>
        </p>
      );
    }
    case "out":
      return <p className="truncate pl-[2ch] text-app-muted">└ {line.t}</p>;
    case "spin":
      return (
        <p className="mt-1 truncate text-app-muted">
          <Braille active={live} className="text-lamp" /> {line.t}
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
        <div className="mt-3 rounded-[6px] px-3 py-1.5 text-app-fg shadow-[inset_0_0_0_1px_rgb(255_255_255/0.12)]">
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
  // Switching tabs cross-fades the pane (a quick 160 ms, so a click never
  // waits on it); lines that arrive after that slide in on their own.
  const items = lines.map((l, i) => (
    <div
      key={working && i === lines.length - 1 ? "tail" : `${l.k}-${i}`}
      className={i >= atMount ? css.lineIn : undefined}
    >
      <TermLine line={l} def={def} live={live} last={i >= lines.length - (working ? 2 : 1)} draft={st.draft ?? ""} />
    </div>
  ));
  const swap = reduce ? css.fadeIn : css.swap;
  if (!compact)
    return <div className={`${swap} flex-1 overflow-hidden px-4 py-3 font-term text-[12.5px] leading-[1.75]`}>{items}</div>;
  // The short pane keeps the resume line at the top (it is what waking
  // means) and the rest under it, from the top while it fits, then pinned
  // to the newest line, older ones scrolling away as in a terminal.
  return (
    <div className={`${swap} flex min-h-0 flex-1 flex-col px-4 pt-2.5 pb-3 font-term text-[12px] leading-[1.7]`}>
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

export function AsleepPane({ def }: { def: TabDef }) {
  return (
    <div className={`${css.fadeIn} flex flex-1 flex-col items-center justify-center gap-3 px-6 text-center`}>
      <StatusMark status="asleep" size="md" label={false} />
      <p className="font-sans text-[13.5px] text-app-fg">{def.name} is asleep, using no memory.</p>
      <p className="font-sans text-[12.5px] text-app-muted">
        <span className="pointer-coarse:hidden">Click</span>
        <span className="hidden pointer-coarse:inline">Tap</span> it to wake the same session.
      </p>
    </div>
  );
}

// The alt+g picker: every session on disk, filtered as you type.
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
      className={`${css.picker} absolute top-[60px] right-0 left-0 z-10 mx-auto w-[min(540px,calc(100%-48px))]`}
    >
      <div className="field overflow-hidden rounded-[12px] bg-app-side shadow-[0_0_0_1px_rgb(255_255_255/0.1),inset_0_1px_0_rgb(255_255_255/0.05),0_24px_60px_-20px_rgb(0_0_0/0.8),0_8px_20px_-10px_rgb(0_0_0/0.6)]">
        <label className="flex h-11 items-center gap-2.5 border-b border-app-line px-3.5">
          <Search className="size-3.5 flex-none text-app-muted" strokeWidth={1.75} aria-hidden />
          <input
            ref={inputRef}
            value={q}
            readOnly={!user}
            tabIndex={user ? 0 : -1}
            onChange={(e) => onQuery(e.target.value)}
            onKeyDown={onKey}
            onBlur={onBlur}
            placeholder="search sessions"
            role="combobox"
            aria-expanded={open}
            aria-controls="hero-picker-list"
            aria-activedescendant={list[hi] ? `hero-pick-${hi}` : undefined}
            aria-label="search every session"
            spellCheck={false}
            autoComplete="off"
            className="h-full min-w-0 flex-1 bg-transparent font-sans text-[13.5px] text-app-fg outline-none placeholder:text-app-muted/70"
          />
          <span className="font-term text-[11px] text-app-muted tabular-nums">{list.length} found</span>
        </label>
        <ul id="hero-picker-list" role="listbox" aria-label="sessions" className="relative p-1.5">
              {/* One highlight that slides between rows instead of each row
              lighting on its own: the eye follows it. */}
          <li
            aria-hidden
            role="presentation"
            data-on={list.length > 0}
            className={`${css.hi} pointer-events-none absolute top-1.5 right-1.5 left-1.5 h-[30px] rounded-[6px]`}
            style={{ transform: `translateY(${Math.min(hi, Math.max(0, list.length - 1)) * 30}px)` }}
          />
          {list.length === 0 && (
            <li className="flex h-[30px] items-center px-2.5 font-sans text-[12.5px] text-app-muted">
              no session matches &ldquo;{q.trim()}&rdquo;
            </li>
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
              className={`${css.option} relative flex h-[30px] cursor-default items-center gap-2.5 rounded-[6px] px-2.5`}
            >
              <AgentGlyph agent={s.agent} className="size-3 text-app-muted" />
              <span className="truncate font-sans text-[13px] text-app-fg">{s.title}</span>
              <span className="flex-none font-term text-[11px] text-app-muted">~/{s.folder}</span>
              <span className="ml-auto flex-none font-term text-[11px] text-app-muted">
                {s.tab ? "open" : s.when}
              </span>
            </li>
          ))}
        </ul>
      </div>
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
