"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import { Search } from "lucide-react";
import { Chevron } from "@/components/ui/arrow";
import { Key, Keys } from "@/components/ui/keys";
import { Live } from "@/components/ui/live";
import { AgentGlyph, StatusMark } from "@/components/ui/marks";
import { wall } from "@/lib/wall";
import { DriftRow, type Avoid } from "./sessions/drift-row";
import { deal, resumeCommand, SESSIONS, type WallSession } from "./sessions/data";
import "./sessions/wall.css";

// The session wall (DESIGN.md, "02 Sessions"): every session on disk
// drifting past in rows, and a field to search them. Typing stills the
// wall; matches light up, get a lamplight underline and glide into view
// clear of the field, the rest go dim. Up and down pick one, enter "opens"
// it as kennel would.

const SPEEDS = [22, 16, 28, 19, 25, 14, 30, 18];

// The three words the placeholder suggests, as chips you can tap on a phone:
// they search without opening the on-screen keyboard, which would cover
// the wall the matches light up on.
const TRIES = ["auth", "twice", "tray"];

function Item({
  s,
  state,
  hi,
  onOpen,
}: {
  s: WallSession;
  state: "rest" | "hit" | "dim";
  hi: boolean;
  onOpen: (s: WallSession) => void;
}) {
  // A lit match opens on a tap or click, as enter does. The wall is hidden
  // from assistive tech; the field (up, down, enter) is the accessible way.
  return (
    <span
      className="ks-item"
      data-sid={s.i}
      data-state={state}
      data-hi={hi}
      onClick={state === "hit" ? () => onOpen(s) : undefined}
    >
      <AgentGlyph agent={s.agent} className="ks-glyph size-3" />
      <span className="ks-title">{s.title}</span>
      <span className="ks-project">~/{s.project}</span>
    </span>
  );
}

// A tab that just opened works for a moment (the resume), then settles to
// running, so nothing spins at rest. Keyed by session, so each open replays.
function OpenedMark() {
  // 0 working, 1 crossfading to running, 2 running (the spinner is gone).
  const [phase, setPhase] = useState(0);
  useEffect(() => {
    const a = setTimeout(() => setPhase(1), 1100);
    const b = setTimeout(() => setPhase(2), 1500);
    return () => {
      clearTimeout(a);
      clearTimeout(b);
    };
  }, []);
  const settled = phase > 0;
  return (
    <span className="relative flex size-2.5 flex-none">
      {phase < 2 && (
        <span className="ks-mark absolute inset-0 flex" data-on={!settled}>
          <Live as="span" className="flex">
            <StatusMark status="working" size="sm" label={false} />
          </Live>
        </span>
      )}
      <span className="ks-mark absolute inset-0 flex" data-on={settled}>
        <StatusMark status="running" size="sm" label={false} tone="page" />
      </span>
    </span>
  );
}

function Rows({
  rows,
  q,
  pickId,
  held,
  avoid,
  fade,
  className,
  onOpen,
}: {
  rows: WallSession[][];
  q: string;
  pickId: number | null;
  held: boolean;
  avoid: Avoid;
  fade: number;
  className: string;
  onOpen: (s: WallSession) => void;
}) {
  return (
    <div className={className}>
      {rows.map((row, r) => {
        const hits = q ? row.filter((s) => s.hay.includes(q)) : [];
        // The picked match pulls its own row; other rows show their nearest.
        const seek = hits.some((s) => s.i === pickId) ? [pickId!] : hits.map((s) => s.i);
        return (
          <DriftRow
            key={r}
            held={held}
            seek={seek}
            avoid={avoid}
            speed={SPEEDS[r % SPEEDS.length]}
            reverse={r % 2 === 1}
            gap={12}
            fade={fade}
          >
            {row.map((s) => (
              <Item
                key={s.i}
                s={s}
                hi={s.i === pickId}
                state={!q ? "rest" : s.hay.includes(q) ? "hit" : "dim"}
                onOpen={onOpen}
              />
            ))}
          </DriftRow>
        );
      })}
    </div>
  );
}

export function SessionWall() {
  const [query, setQuery] = useState("");
  const [focused, setFocused] = useState(false);
  const [hi, setHi] = useState(0);
  const [opened, setOpened] = useState<WallSession | null>(null);
  // Counts opens, so the mark replays on each one but not as the row leaves.
  const [opens, setOpens] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const field = useRef<HTMLLabelElement>(null);
  const under = useRef<HTMLDivElement>(null);
  const wrap = useRef<HTMLDivElement>(null);
  const [small, setSmall] = useState(false);
  useEffect(() => {
    // Narrow, or under a finger (where the chips say the words instead).
    const mq = window.matchMedia("(max-width: 639px), (pointer: coarse)");
    const on = () => setSmall(mq.matches);
    on();
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  }, []);
  const desktop = useMemo(() => deal(8), []);
  const phone = useMemo(() => deal(5), []);

  const q = query.trim().toLowerCase();
  const found = useMemo(() => (q ? SESSIONS.filter((s) => s.hay.includes(q)) : []), [q]);
  const pick = found.length ? found[Math.min(hi, found.length - 1)] : null;
  const held = focused || q.length > 0;

  // Matches park clear of the field and the line under it.
  const avoid = useMemo<Avoid>(
    () => () =>
      [field.current, under.current]
        .map((el) => el?.getBoundingClientRect())
        .filter((r): r is DOMRect => !!r && r.width > 0 && r.height > 0),
    [],
  );

  const open = (s: WallSession) => {
    setOpened(s);
    setOpens((n) => n + 1);
    // The lights come on where the session opened.
    const items = document.querySelectorAll<HTMLElement>(`.ks-wall [data-sid="${s.i}"]`);
    for (const el of items) {
      const r = el.getBoundingClientRect();
      if (r.width && r.left >= 0 && r.right <= window.innerWidth) {
        wall({ type: "burst", x: r.left + r.width / 2, y: r.top + r.height / 2, count: 6 });
        break;
      }
    }
  };

  const onKey = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!found.length) return;
      const d = e.key === "ArrowDown" ? 1 : -1;
      setHi((h) => (Math.min(h, found.length - 1) + d + found.length) % found.length);
      setOpened(null);
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (pick) open(pick);
    } else if (e.key === "Escape") {
      e.preventDefault();
      if (query || opened) {
        setQuery("");
        setOpened(null);
        setHi(0);
      } else input.current?.blur();
    }
  };

  // A tap on a lit match picks it and opens it.
  const tapOpen = (s: WallSession) => {
    const at = found.findIndex((f) => f.i === s.i);
    if (at >= 0) setHi(at);
    open(s);
  };

  // Clearing keeps the keyboard where it was: the field stays focused if it
  // was, and a search started from a chip doesn't open the keyboard now.
  const clear = (refocus = true) => {
    setQuery("");
    setOpened(null);
    setHi(0);
    if (refocus) input.current?.focus();
  };

  const tryWord = (w: string) => {
    setOpened(null);
    setHi(0);
    setQuery((cur) => (cur.trim().toLowerCase() === w ? "" : w));
  };

  // On a touch screen the keyboard takes the bottom half: bring the field
  // to the top, at once, so the wall under it stays in sight.
  const onFocus = () => {
    setFocused(true);
    if (window.matchMedia("(pointer: coarse)").matches) {
      wrap.current?.scrollIntoView({ block: "start", behavior: "instant" });
    }
  };

  const note = !q
    ? `${SESSIONS.length} sessions from every project, from any terminal, any date.`
    : found.length
      ? null
      : `Nothing says “${query.trim()}”. Try auth, twice or tray.`;

  return (
    <div className="relative">
      {/* The field: above the wall on phones, centred over it from sm. */}
      <div className="relative z-10 px-5 sm:pointer-events-none sm:absolute sm:inset-0 sm:flex sm:items-center sm:justify-center">
        <div aria-hidden className="ks-clearing absolute top-1/2 left-1/2 hidden -translate-x-1/2 -translate-y-1/2 sm:block" />
        <div ref={wrap} className="pointer-events-auto relative mx-auto w-full max-w-[560px] scroll-mt-[72px]">
          <label ref={field} className="ks-field field" data-query={!!query}>
            <Search className="ks-icon size-4 flex-none" strokeWidth={1.5} absoluteStrokeWidth aria-hidden />
            <input
              ref={input}
              id="session-search"
              value={query}
              onChange={(e) => {
                setQuery(e.target.value);
                setHi(0);
                setOpened(null);
              }}
              onKeyDown={onKey}
              onFocus={onFocus}
              onBlur={() => setFocused(false)}
              placeholder={small ? "search every session" : "search every session: try auth, twice or tray"}
              aria-label="search every session"
              aria-describedby="session-search-note"
              spellCheck={false}
              autoComplete="off"
              enterKeyHint="go"
              className="h-full min-w-0 flex-1 bg-transparent font-sans text-[16px] text-chalk outline-none placeholder:text-smoke"
            />
            <span className="relative hidden h-[18px] flex-none items-center pointer-fine:sm:flex">
              <span className="ks-swap flex" data-on={!query}>
                <Keys keys="alt+g" />
              </span>
              <button
                type="button"
                onClick={() => clear()}
                data-on={!!query}
                tabIndex={-1}
                aria-label="clear the search"
                className="ks-swap ks-clear absolute top-1/2 right-0 flex -translate-y-1/2 rounded-(--radius-key)"
              >
                <Key>esc</Key>
              </button>
            </span>
            {/* A phone has no esc: a drawn x, 44 px to the thumb, that comes
                in once there is something to clear. */}
            <button
              type="button"
              // Keep the keyboard as it is: don't steal the field's focus.
              onPointerDown={(e) => e.preventDefault()}
              onClick={() => clear(document.activeElement === input.current)}
              data-on={!!query}
              aria-label="clear the search"
              className="ks-swap ks-x -mr-1.5 flex size-11 flex-none items-center justify-center rounded-(--radius-control) text-smoke pointer-fine:sm:hidden"
            >
              <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth={1.5} strokeLinecap="round" className="size-4" aria-hidden>
                <path d="m4.5 4.5 7 7m0-7-7 7" />
              </svg>
            </button>
          </label>

          {/* Touch screens: the placeholder's three words, as chips. A tap
              searches without the keyboard; the same chip again clears it.
              A phone held sideways is wide enough for sm, and its keyboard
              would cover the whole wall, so it gets them too. */}
          <div className="mt-3 flex justify-center gap-2 pointer-fine:sm:hidden" role="group" aria-label="try a search">
            {TRIES.map((w) => {
              const on = q === w;
              return (
                <button
                  key={w}
                  type="button"
                  aria-pressed={on}
                  onClick={() => tryWord(w)}
                  className="ks-try press t-label h-11 rounded-(--radius-chip) px-4"
                  data-on={on}
                >
                  {w}
                </button>
              );
            })}
          </div>

          {/* Under the field: what opened, or how many match. A fixed box
              (absolutely placed from sm), so nothing moves while you type. */}
          <div ref={under} className="relative mt-3 flex h-11 justify-center sm:absolute sm:inset-x-0 sm:top-full sm:h-auto">
            <div
              className="ks-opened absolute top-0 flex h-9 max-w-full items-center gap-2.5 pr-3.5 pl-3 font-sans text-[14px] text-ash"
              data-on={!!opened}
              aria-hidden={!opened}
            >
              <OpenedMark key={opens} />
              {/* On a phone the id needs the room. */}
              <span className="whitespace-nowrap">
                opened<span className="hidden sm:inline"> in a tab</span>
              </span>
              <span aria-hidden className="text-smoke">
                ·
              </span>
              <code className="t-code truncate text-chalk">{opened ? resumeCommand(opened) : ""}</code>
            </div>
            <p
              id="session-search-note"
              className="ks-note t-small flex flex-wrap items-center justify-center gap-x-1.5 gap-y-1 text-center text-smoke"
              data-on={!opened}
              aria-live="polite"
            >
              {/* Its own box, so the two lines a phone needs balance. */}
              {note ? <span className="text-balance">{note}</span> : (
                <>
                  {/* The picked one by name, so it reads even mid-glide. A
                      touch screen has no picking: the lit ones are right
                      there to tap, so it says how many and how. */}
                  <span className="tabular-nums pointer-coarse:hidden">
                    {found.length > 1 && pick ? `${found.indexOf(pick) + 1} of ${found.length}` : "1 match"}
                  </span>
                  <span aria-hidden className="pointer-coarse:hidden">
                    ·
                  </span>
                  <span className="max-w-[24ch] truncate text-ash pointer-coarse:hidden">{pick?.title}</span>
                  <span className="hidden tabular-nums pointer-coarse:inline">
                    {found.length === 1 ? "1 match lit" : `${found.length} matches lit`}
                  </span>
                  <span className="hidden items-center gap-1.5 pointer-fine:sm:inline-flex">
                    <span aria-hidden>·</span>
                    <Key>
                      <Chevron open className="size-2.5" />
                    </Key>
                    <Key>
                      <Chevron className="size-2.5" />
                    </Key>
                    <span>to pick,</span>
                    <Key>enter</Key>
                    <span>to open</span>
                  </span>
                  <span className="hidden pointer-fine:inline pointer-fine:sm:hidden">· enter opens it</span>
                  <span className="hidden pointer-coarse:inline">
                    · tap {found.length === 1 ? "it" : "one"} to open it
                  </span>
                </>
              )}
            </p>
          </div>
        </div>
      </div>

      <div aria-hidden className="ks-wall py-4 sm:py-8">
        <Rows
          rows={desktop}
          q={q}
          pickId={pick?.i ?? null}
          held={held}
          avoid={avoid}
          fade={72}
          onOpen={tapOpen}
          className="hidden space-y-3 sm:block"
        />
        <Rows
          rows={phone}
          q={q}
          pickId={pick?.i ?? null}
          held={held}
          avoid={avoid}
          fade={40}
          onOpen={tapOpen}
          className="space-y-3 sm:hidden"
        />
      </div>
    </div>
  );
}
