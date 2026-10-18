"use client";

import { useEffect, useRef, useState } from "react";
import { animate } from "motion/react";
import { Keys } from "./marks";

type Light = "working" | "waiting" | "idle" | "asleep";
type Win = { name: string; light: Light; mb: number };

const NAMES = [
  "fix login 500", "rate limiter", "hero copy", "dark mode", "release notes", "move auth",
  "dotfiles", "csv import", "docs search", "ws leak", "pricing typo", "presence dots",
  "og images", "passkeys", "flaky upload", "cold start",
];
const START: Light[] = [
  "working", "idle", "waiting", "idle", "idle", "asleep",
  "idle", "idle", "asleep", "working", "idle", "asleep",
  "idle", "asleep", "idle", "idle",
];
const WINDOWS: Win[] = NAMES.map((name, i) => ({
  name,
  light: START[i],
  mb: START[i] === "asleep" ? 0 : 240 + ((i * 37) % 90),
}));

// Six windows a floor, three floors, with the door where the middle two of
// the ground floor would be.
const CELL_W = 40;
const CELL_H = 32;
const GAP_X = 12;
const ROWS_Y = [166, 218, 270];
const cells = ROWS_Y.flatMap((y, row) =>
  Array.from({ length: 6 }, (_, col) => ({ x: 70 + col * (CELL_W + GAP_X), y, row, col })),
).filter((c) => !(c.row === 2 && (c.col === 2 || c.col === 3)));

function fill(light: Light) {
  switch (light) {
    case "working":
      return "var(--color-working)";
    case "waiting":
      return "var(--color-warn)";
    case "idle":
      return "color-mix(in oklab, var(--color-accent) 55%, var(--color-mantle))";
    case "asleep":
      return "var(--color-page)";
  }
}

export function NightDemo() {
  const [wins, setWins] = useState(WINDOWS);
  const [shown, setShown] = useState(() => WINDOWS.reduce((n, w) => n + w.mb, 0));
  const timers = useRef<number[]>([]);
  useEffect(() => () => timers.current.forEach(clearTimeout), []);

  const total = wins.reduce((n, w) => n + w.mb, 0);
  const toggleRef = useRef<() => void>(() => {});
  useEffect(() => {
    const controls = animate(shown, total, {
      duration: 0.7,
      ease: [0.23, 1, 0.32, 1],
      onUpdate: (v) => setShown(Math.round(v)),
    });
    return () => controls.stop();
    // Only a new total starts a count; `shown` is where it counts from.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [total]);

  const idle = wins.some((w) => w.light === "idle");
  const lit = wins.filter((w) => w.light !== "asleep").length;

  const toggle = () => {
    timers.current.forEach(clearTimeout);
    timers.current = [];
    if (idle) {
      // One window after another, the way you'd watch lights go out.
      let n = 0;
      wins.forEach((w, i) => {
        if (w.light !== "idle") return;
        timers.current.push(
          window.setTimeout(
            () => setWins((ws) => ws.map((x, j) => (j === i ? { ...x, light: "asleep", mb: 0 } : x))),
            n++ * 70,
          ),
        );
      });
    } else {
      setWins(WINDOWS);
    }
  };

  // alt+shift+z anywhere on the page, as in the app.
  useEffect(() => {
    toggleRef.current = toggle;
  });
  useEffect(() => {
    const run = () => toggleRef.current();
    window.addEventListener("kennel:sleep", run);
    return () => window.removeEventListener("kennel:sleep", run);
  }, []);

  return (
    <div className="mx-auto w-full max-w-[520px]">
      <svg viewBox="0 0 440 340" className="w-full" role="img" aria-label={`a kennel with ${wins.length} tabs, ${lit} awake`}>
        <rect x="50" y="140" width="340" height="192" rx="6" fill="var(--color-mantle)" stroke="var(--color-line-strong)" strokeWidth="1.5" />
        <path d="M14 158 L220 22 L426 158" fill="var(--color-base)" stroke="var(--color-muted)" strokeWidth="9" strokeLinejoin="round" strokeLinecap="round" />
        <text x="220" y="122" textAnchor="middle" fontFamily="var(--font-mono)" fontSize="13" fill="var(--color-subtle)">
          kennel
        </text>
        {cells.map((c, i) => {
          const w = wins[i];
          return (
            <rect
              key={w.name}
              x={c.x}
              y={c.y}
              width={CELL_W}
              height={CELL_H}
              rx="4"
              className={w.light === "working" ? "flicker" : undefined}
              style={{
                fill: fill(w.light),
                stroke: w.light === "asleep" ? "var(--color-line-strong)" : "transparent",
                transition: "fill 420ms cubic-bezier(0.23,1,0.32,1), stroke 420ms ease",
              }}
            >
              <title>{`${w.name}: ${w.light === "idle" ? "awake, idle" : w.light}${w.mb ? `, ${w.mb} MB` : ""}`}</title>
            </rect>
          );
        })}
        <path d="M174 332 V304 A46 46 0 0 1 266 304 V332 Z" fill="var(--color-page)" stroke="var(--color-line-strong)" strokeWidth="1.5" />
        <line x1="0" y1="332.5" x2="440" y2="332.5" stroke="var(--color-line-strong)" strokeWidth="1.5" />
      </svg>

      <div className="mt-6 flex items-center gap-4">
        <div className="min-w-0 flex-1">
          <p className="font-mono text-[28px] leading-none font-medium tracking-[-0.03em] tabular-nums">
            {(shown / 1000).toFixed(2)} GB
          </p>
          <p className="mt-1.5 text-[12.5px] text-subtle" aria-live="polite">
            {lit} of {wins.length} awake
            {idle ? "" : ". The ones working or waiting on you stay up."}
          </p>
        </div>
        <button
          type="button"
          onClick={toggle}
          className="press flex h-9 flex-none items-center gap-2 rounded-lg bg-raised px-3 text-[13px] text-fg shadow-[0_0_0_1px_var(--color-line-strong)] hover:bg-raised-hover"
        >
          {idle ? "sleep idle tabs" : "wake them all"}
          {idle && (
            <span className="hidden sm:inline-flex">
              <Keys keys="alt+shift+z" />
            </span>
          )}
        </button>
      </div>
      <div className="mt-5 flex flex-wrap gap-x-5 gap-y-2 text-[12px] text-subtle">
        {(["working", "waiting", "idle", "asleep"] as Light[]).map((l) => (
          <span key={l} className="inline-flex items-center gap-2">
            <span
              className="size-2.5 rounded-[3px]"
              style={{ background: fill(l), boxShadow: l === "asleep" ? "inset 0 0 0 1px var(--color-line-strong)" : undefined }}
            />
            {l === "waiting" ? "waiting on you" : l === "idle" ? "awake, idle" : l}
          </span>
        ))}
      </div>
    </div>
  );
}
