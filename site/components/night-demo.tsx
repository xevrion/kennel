"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { animate } from "motion/react";
import { KeyButton } from "@/components/restart/key-button";
import { useShown } from "@/components/restart/use-shown";
import { useTimeline } from "@/components/restart/use-timeline";
import "@/components/sleep/house.css";
import { StatusMark } from "@/components/ui/marks";
import { usePrefersReducedMotion } from "@/lib/use-visible";
import { centerOf, wall } from "@/lib/wall";

// 04 Sleep: the kennel at night, the brand's one picture. Sixteen tabs, one
// window each. Lamplight where a tab is awake, a porch light where one waits
// on you, dark where a tab sleeps with its memory given back. "put idle tabs
// to sleep" (alt+shift+z, here and in the app) puts the idle ones out one
// by one; the ones working or waiting stay lit. Click any window to wake or
// sleep just that tab.

type Light = "working" | "waiting" | "idle" | "asleep";
type Win = { name: string; light: Light; mb: number };

// Memory per tab is an example for the drawing, not a measurement.
const START: Win[] = [
  { name: "fix login 500", light: "working", mb: 344 },
  { name: "rate limiter", light: "idle", mb: 262 },
  { name: "hero copy", light: "idle", mb: 236 },
  { name: "dark mode", light: "asleep", mb: 248 },
  { name: "release notes", light: "idle", mb: 228 },
  { name: "move auth", light: "asleep", mb: 254 },
  { name: "ws leak", light: "waiting", mb: 301 },
  { name: "csv import", light: "idle", mb: 219 },
  { name: "docs search", light: "asleep", mb: 233 },
  { name: "dotfiles", light: "idle", mb: 42 },
  { name: "pricing typo", light: "idle", mb: 241 },
  { name: "presence dots", light: "asleep", mb: 226 },
  { name: "og images", light: "idle", mb: 238 },
  { name: "passkeys", light: "working", mb: 318 },
  { name: "flaky upload", light: "idle", mb: 247 },
  { name: "cold start", light: "asleep", mb: 229 },
];
// The order the idle lights go out in: scattered, the way you'd watch a
// house go to bed, not row by row.
const OUT_ORDER = [7, 1, 12, 4, 10, 2, 14, 9];

const SAID: Record<Light, string> = {
  working: "working · stays awake",
  waiting: "waiting on you · stays awake",
  idle: "asleep · memory back",
  asleep: "resumed · same session",
};
const LABEL: Record<Light, string> = {
  working: "working",
  waiting: "waiting on you",
  idle: "awake, idle",
  asleep: "asleep",
};

const awake = (w: Win) => w.light !== "asleep";
const memory = (ws: Win[]) => ws.reduce((n, w) => n + (awake(w) ? w.mb : 0), 0);
const fmt = (n: number) => Math.round(n).toLocaleString("en-US");

export function NightDemo() {
  const reduce = usePrefersReducedMotion();
  const tl = useTimeline();
  const noteTl = useTimeline();
  const [wins, setWins] = useState(START);
  const [note, setNote] = useState<{ i: number; text: string } | null>(null);
  const [said, setSaid] = useState<"hint" | "why">("hint");
  const target = useRef<Win[] | null>(null);
  const house = useRef<HTMLDivElement>(null);
  const mbEl = useRef<HTMLSpanElement>(null);
  const shownMb = useRef(memory(START));

  // A sequence that is still playing when the house leaves the screen ends
  // at once, so no timer runs out of sight.
  const finish = useCallback(() => {
    if (!target.current) return;
    tl.clear();
    setWins(target.current);
    target.current = null;
  }, [tl]);

  const [ref, shown] = useShown<HTMLDivElement>((on) => {
    if (!on) finish();
  });

  const idleAwake = wins.some((w, i) => w.light === "idle" && START[i].light === "idle");
  const mode: "sleep" | "wake" = idleAwake ? "sleep" : "wake";

  // What the windows are (or are about to be, mid-sequence), for handlers.
  const winsRef = useRef(wins);
  useEffect(() => {
    winsRef.current = wins;
  });
  const current = () => target.current ?? winsRef.current;

  const toggle = useCallback(() => {
    const now = target.current ?? winsRef.current;
    finish();
    noteTl.clear();
    setNote(null);
    const sleeping = now.some((w, i) => w.light === "idle" && START[i].light === "idle");
    const order = sleeping ? OUT_ORDER : [...OUT_ORDER].reverse();
    const next = now.map((w, i) =>
      START[i].light !== "idle" ? w : { ...w, light: (sleeping ? "asleep" : "idle") as Light },
    );
    const moving = order.filter((i) => now[i].light !== next[i].light);
    setSaid(sleeping ? "why" : "hint");
    if (sleeping) wall({ type: "sleep" });
    else if (house.current) wall({ type: "burst", ...centerOf(house.current), count: 12 });
    if (reduce) {
      setWins(next);
      return;
    }
    // One window after another: 70 ms apart going out, 40 ms coming on.
    const step = sleeping ? 70 : 40;
    target.current = next;
    moving.forEach((i, n) =>
      tl.at(n * step, () => setWins((ws) => ws.map((w, j) => (j === i ? next[i] : w)))),
    );
    tl.at(moving.length * step, () => {
      target.current = null;
    });
  }, [finish, noteTl, reduce, tl]);

  // alt+shift+z anywhere on the page (components/page-keys.tsx) sends this.
  const toggleRef = useRef(toggle);
  useEffect(() => {
    toggleRef.current = toggle;
  });
  useEffect(() => {
    const run = () => toggleRef.current();
    window.addEventListener("kennel:sleep", run);
    return () => window.removeEventListener("kennel:sleep", run);
  }, []);

  const press = (i: number) => {
    const w = current()[i];
    finish();
    if (w.light === "asleep" || w.light === "idle") {
      const light: Light = w.light === "asleep" ? "idle" : "asleep";
      setWins((ws) => ws.map((x, j) => (j === i ? { ...x, light } : x)));
    }
    setNote({ i, text: SAID[w.light] });
    noteTl.clear();
    noteTl.at(1600, () => setNote(null));
  };

  // The memory readout counts to each new total, picking up from wherever
  // it is, so a run of lights going out reads as one smooth count down.
  const total = memory(wins);
  useEffect(() => {
    const el = mbEl.current;
    if (!el) return;
    if (reduce) {
      shownMb.current = total;
      el.textContent = fmt(total);
      return;
    }
    const c = animate(shownMb.current, total, {
      duration: total < shownMb.current ? 0.9 : 0.5,
      ease: total < shownMb.current ? [0.45, 0, 0.25, 1] : [0.22, 1, 0.36, 1],
      onUpdate: (v) => {
        shownMb.current = v;
        el.textContent = fmt(v);
      },
    });
    return () => c.stop();
  }, [total, reduce]);

  const count = wins.filter(awake).length;

  // The house is one stop for the tab key; the arrow keys move between its
  // windows (home and end jump to the first and last).
  const [focusAt, setFocusAt] = useState(0);
  const grid = useRef<HTMLDivElement>(null);
  const onGridKey = (e: React.KeyboardEvent) => {
    const step: Record<string, number> = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: 4, ArrowUp: -4 };
    let next = focusAt;
    if (e.key in step) next = focusAt + step[e.key];
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = wins.length - 1;
    else return;
    e.preventDefault();
    if (next < 0 || next >= wins.length) return;
    setFocusAt(next);
    grid.current?.querySelectorAll<HTMLButtonElement>("button")[next]?.focus();
  };

  return (
    <div ref={ref} data-live={shown ? "on" : "off"} className="mx-auto w-full max-w-[460px]">
      <div ref={house} className="house">
        {/* The outline, in the house's own 400 x 384 box: the roof (the one
            stroke at chalk 25%), two walls from under its eaves, and the
            ground they stand on, both at the hairline's 14%. */}
        <svg viewBox="0 0 400 384" className="house-frame" fill="none" strokeLinecap="round" aria-hidden>
          <path
            d="M24 96 L200 14 L376 96"
            stroke="rgb(237 236 231 / 0.25)"
            strokeWidth={1.5}
            strokeLinejoin="round"
            vectorEffect="non-scaling-stroke"
          />
          <path
            d="M34 91.3 V380 M366 91.3 V380 M10 380 H390"
            stroke="rgb(237 236 231 / 0.14)"
            strokeWidth={1.5}
            vectorEffect="non-scaling-stroke"
          />
        </svg>
        <div
          ref={grid}
          className="house-grid"
          role="group"
          aria-label={`kennel with ${wins.length} tabs, ${count} awake. Arrow keys move between them.`}
          onKeyDown={onGridKey}
        >
          {wins.map((w, i) => (
            <button
              key={w.name}
              type="button"
              tabIndex={i === focusAt ? 0 : -1}
              onFocus={() => setFocusAt(i)}
              className="house-win"
              data-light={w.light}
              data-note={note?.i === i}
              aria-label={`${w.name}, ${LABEL[w.light]}`}
              onClick={() => press(i)}
            >
              {w.light === "waiting" && <span aria-hidden className="house-glow" />}
              <span aria-hidden className="house-bloom" />
              <span aria-hidden className="house-lit">
                {w.light === "working" ? (
                  <svg viewBox="0 0 10 10" fill="none" className="house-mark spin">
                    <path d="M5 .75A4.25 4.25 0 1 1 .75 5" stroke="currentColor" strokeWidth={1.5} strokeLinecap="round" />
                  </svg>
                ) : (
                  <svg viewBox="0 0 13 10" fill="none" className="house-mark house-prompt">
                    <path
                      d="M1.25 2 4.5 5 1.25 8M7 8.25h4.75"
                      stroke="currentColor"
                      strokeWidth={1.5}
                      strokeLinecap="round"
                      strokeLinejoin="round"
                    />
                  </svg>
                )}
              </span>
              {w.light === "waiting" && (
                <span aria-hidden className="house-wait">
                  <StatusMark status="waiting" size="lg" label={false} halo />
                </span>
              )}
              <span aria-hidden className="house-name t-label">
                {note?.i === i ? note.text : w.name}
              </span>
            </button>
          ))}
        </div>
      </div>

      {/* Readout and controls line up with the house's walls. */}
      <div className="px-[8.5%]">
        <div className="mt-6 flex items-baseline justify-between gap-6">
          <p className="flex items-baseline gap-2">
            <span className="t-data text-[32px] text-chalk">{count}</span>
            <span className="t-label text-smoke">awake</span>
          </p>
          <p className="flex items-baseline gap-2">
            <span ref={mbEl} className="t-data text-[32px] text-chalk">
              {fmt(memory(START))}
            </span>
            <span className="t-label text-smoke">MB</span>
          </p>
        </div>
        <p className="t-label mt-2.5 text-right text-smoke">example figures, not a measurement</p>

        <div className="mt-7 flex flex-wrap items-center gap-x-4 gap-y-3">
          <KeyButton
            labels={["put idle tabs to sleep", "wake them again"]}
            showing={mode === "sleep" ? 0 : 1}
            keys="alt+shift+z"
            onClick={toggle}
          />
          <span className="t-small grid text-smoke" aria-live="polite">
            {(["hint", "why"] as const).map((k) => (
              <span
                key={k}
                aria-hidden={k !== said}
                className="[grid-area:1/1] transition-[opacity,filter] duration-200 ease-(--ease-ui)"
                style={k === said ? undefined : { opacity: 0, filter: "blur(2px)" }}
              >
                {k === "hint" ? "or click a window to wake or sleep one tab" : "never while its agent works or waits on you"}
              </span>
            ))}
          </span>
        </div>
      </div>
    </div>
  );
}
