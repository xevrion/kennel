"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import { Search } from "lucide-react";
import { Chevron } from "@/components/ui/arrow";
import { Key, Keys } from "@/components/ui/keys";
import { Live } from "@/components/ui/live";
import { AgentGlyph, StatusMark } from "@/components/ui/marks";
import { Marquee } from "@/components/ui/marquee";
import { deal, resumeCommand, SESSIONS, type WallSession } from "./sessions/data";
import "./sessions/wall.css";

// The session wall (DESIGN.md, "02 Sessions"): every session on disk
// drifting past in rows, and a field to search them. Typing stills the
// wall; matches light up and get a lamplight underline, the rest go dim.
// Up and down pick one, enter "opens" it as kennel would.

const SPEEDS = [22, 16, 28, 19, 25, 14, 30, 18];

function Item({ s, state, hi }: { s: WallSession; state: "rest" | "hit" | "dim"; hi: boolean }) {
  return (
    <span className="ks-item" data-state={state} data-hi={hi}>
      <AgentGlyph agent={s.agent} className="ks-glyph size-3" />
      <span className="ks-title">{s.title}</span>
      <span className="ks-project">~/{s.project}</span>
    </span>
  );
}

function Rows({
  rows,
  q,
  hiId,
  held,
  className,
}: {
  rows: WallSession[][];
  q: string;
  hiId: number | null;
  held: boolean;
  className: string;
}) {
  return (
    <div className={className}>
      {rows.map((row, r) => (
        <Marquee key={r} held={held} speed={SPEEDS[r % SPEEDS.length]} reverse={r % 2 === 1} gap={14}>
          {row.map((s) => (
            <Item
              key={s.i}
              s={s}
              hi={s.i === hiId}
              state={!q ? "rest" : s.hay.includes(q) ? "hit" : "dim"}
            />
          ))}
        </Marquee>
      ))}
    </div>
  );
}

export function SessionWall() {
  const [query, setQuery] = useState("");
  const [focused, setFocused] = useState(false);
  const [hi, setHi] = useState(0);
  const [opened, setOpened] = useState<WallSession | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const [small, setSmall] = useState(false);
  useEffect(() => {
    const mq = window.matchMedia("(max-width: 639px)");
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

  const onKey = (e: React.KeyboardEvent<HTMLInputElement>) => {
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!found.length) return;
      const d = e.key === "ArrowDown" ? 1 : -1;
      setHi((h) => (Math.min(h, found.length - 1) + d + found.length) % found.length);
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (pick) setOpened(pick);
    } else if (e.key === "Escape") {
      e.preventDefault();
      if (query || opened) {
        setQuery("");
        setOpened(null);
        setHi(0);
      } else input.current?.blur();
    }
  };

  const clear = () => {
    setQuery("");
    setOpened(null);
    setHi(0);
    input.current?.focus();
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
        <div
          aria-hidden
          className="ks-clearing absolute top-1/2 left-1/2 hidden h-[260px] w-[min(920px,140%)] -translate-x-1/2 -translate-y-1/2 sm:block"
        />
        <div className="pointer-events-auto relative mx-auto w-full max-w-[560px]">
          <label className="field flex h-[52px] cursor-text items-center gap-3 rounded-[12px] bg-pane pr-3 pl-4 shadow-[0_0_0_1px_var(--rule-hi),inset_0_1px_0_rgb(255_255_255/0.05),0_24px_60px_-24px_rgb(0_0_0/0.9),0_8px_24px_-12px_rgb(0_0_0/0.6)]">
            <Search className="size-[18px] flex-none text-smoke" strokeWidth={1.75} aria-hidden />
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
              onFocus={() => setFocused(true)}
              onBlur={() => setFocused(false)}
              placeholder={small ? "search: try auth, twice or tray" : "search every session: try auth, twice or tray"}
              aria-label="search every session"
              aria-describedby="session-search-note"
              spellCheck={false}
              autoComplete="off"
              enterKeyHint="go"
              className="h-full min-w-0 flex-1 bg-transparent font-sans text-[16px] text-chalk outline-none placeholder:text-smoke"
            />
            <span className="relative hidden h-[18px] flex-none items-center sm:flex">
              <span className="ks-swap flex" data-on={!query}>
                <Keys keys="alt+g" />
              </span>
              <button
                type="button"
                onClick={clear}
                data-on={!!query}
                tabIndex={-1}
                aria-label="clear the search"
                className="ks-swap press absolute top-1/2 right-0 flex -translate-y-1/2 items-center gap-1.5 rounded-(--radius-key) text-[12px] text-smoke hover:text-ash"
              >
                <Key>esc</Key>
              </button>
            </span>
          </label>

          {/* Under the field: what opened, or how many match. A fixed box
              (absolutely placed from sm), so nothing moves while you type. */}
          <div className="relative mt-3 flex h-11 justify-center sm:absolute sm:inset-x-0 sm:top-full sm:h-auto">
            <div
              className="ks-opened panel absolute top-0 flex h-9 max-w-full items-center gap-2.5 px-3.5 font-sans text-[13.5px] text-ash"
              data-on={!!opened}
              aria-hidden={!opened}
            >
              <Live as="span" className="flex">
                <StatusMark status="working" size="sm" label={false} />
              </Live>
              <span className="whitespace-nowrap">opened in a tab</span>
              <span className="text-smoke">·</span>
              <code className="t-code truncate text-chalk">{opened ? resumeCommand(opened) : ""}</code>
            </div>
            <p
              id="session-search-note"
              className="ks-note t-small flex flex-wrap items-center justify-center gap-x-1.5 gap-y-1 text-center text-smoke"
              data-on={!opened}
              aria-live="polite"
            >
              {note ?? (
                <>
                  {/* The picked one by name: on the moving wall it may sit
                      off the edge. */}
                  <span className="tabular-nums">
                    {found.length > 1 && pick ? `${found.indexOf(pick) + 1} of ${found.length}` : "1 match"}
                  </span>
                  <span>·</span>
                  <span className="max-w-[24ch] truncate text-ash">{pick?.title}</span>
                  <span className="hidden items-center gap-1.5 sm:inline-flex">
                    <span>·</span>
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
                  <span className="sm:hidden">· enter opens one</span>
                </>
              )}
            </p>
          </div>
        </div>
      </div>

      <div aria-hidden className="ks-wall py-4 sm:py-8">
        <Rows rows={desktop} q={q} hiId={pick?.i ?? null} held={held} className="hidden space-y-3 sm:block" />
        <Rows rows={phone} q={q} hiId={pick?.i ?? null} held={held} className="space-y-3 sm:hidden" />
      </div>
    </div>
  );
}
