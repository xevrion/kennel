"use client";

import { animate, AnimatePresence, motion, useMotionValue, useTransform } from "motion/react";
import { useCallback, useEffect, useRef, useState } from "react";
import { Band, BandNote } from "@/components/ui/band";
import { Dashes } from "@/components/ui/frame";
import { FACES, Iso, LINE, onFront, p, poly } from "@/components/ui/iso";
import { Keys } from "@/components/ui/keys";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";

// The kennel at night, as a line drawing: a house with sixteen windows, one
// per tab. Lit where a tab is awake, dark where one sleeps with its memory
// given back; the meter on the side wall counts what's still in use. Put
// the idle tabs to bed (alt+shift+z, here and in the app) and their lights
// go out one by one, a z drifting up from each, while the ones working or
// waiting on you stay on. Click a window to wake or sleep just that tab. It
// plays by itself while on screen until you touch it.

type Light = "working" | "waiting" | "idle" | "asleep";

// Memory per tab is an example for the drawing, not a measurement.
const TABS: { name: string; light: Light; mb: number }[] = [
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
const START = TABS.map((t) => t.light);
// The order the idle lights go out in: scattered, the way a house goes to
// bed, not row by row.
const OUT_ORDER = [7, 1, 12, 4, 10, 2, 14, 9];

const LABEL: Record<Light, string> = {
  working: "working, stays up",
  waiting: "waits on you, stays up",
  idle: "awake, idle",
  asleep: "asleep, memory back",
};

const awake = (l: Light) => l !== "asleep";
const memory = (ls: Light[]) => ls.reduce((n, l, i) => n + (awake(l) ? TABS[i].mb : 0), 0);
const fmt = (n: number) => Math.round(n).toLocaleString("en-US");

// The house: x along its front, y front to back, z up. Sixteen windows on
// the front, four by four, under a pitched roof.
const S = 15;
const W = 16;
const D = 8;
const H = 13;
const RIDGE = H + 7;
const EAVE = 0.6; // how far the roof reaches past the walls
const EAVE_Z = H - (EAVE * (RIDGE - H)) / (W / 2);
const FASCIA = 0.45;
const WIN = { w: 2.6, h: 1.9, gx: 1.12, gz: 1.08 };
const winAt = (i: number) => {
  const c = i % 4;
  const r = Math.floor(i / 4);
  // Where it sits on the front, in the face's own pixels from the eave's
  // left end: u across, v down.
  return { u: (WIN.gx + c * (WIN.w + WIN.gx)) * S, v: (WIN.gz + r * (WIN.h + WIN.gz)) * S };
};
// The meter on the side wall.
const METER = { y0: 1.2, y1: 6.2, z0: 3, z1: 5.6, d: 0.45 };
// The ground it stands on.
const PLATE = { x0: -2.5, x1: W + 3, y0: -1.5, y1: D + 3.5, h: 0.5 };

const xy = (x: number, y: number, z: number) => p(x, y, z).split(",").map(Number) as [number, number];
// The side wall's own text transform: facing down-right, reading from the
// front to the back.
const onSide = (x: number, y: number, z: number) => {
  const [e, f] = xy(x, y, z);
  return `matrix(0.866 -0.5 0 1 ${e} ${f})`;
};

const NOTES = [
  { title: "Never mid-work", text: "Not while its agent works, waits on you or runs a build." },
  { title: "By itself, if you like", text: "Set it to 15 minutes, an hour or four, and idle tabs sleep on their own." },
  {
    title: "See where it stopped",
    text: "A sleeping tab shows its last screen, dimmed but readable. Waking, it keeps that screen for at most 2.5 seconds, until the agent has drawn.",
  },
  {
    title: "Checked before it wakes",
    text: "If another program may have a Claude or Codex tab's session open, Kennel asks first and names it.",
  },
];

export function Lights({ head }: { head: React.ReactNode }) {
  const [ref, on] = useVisible<SVGSVGElement>();
  const svg = useRef<SVGSVGElement | null>(null);
  const reduce = usePrefersReducedMotion();
  const [lights, setLights] = useState<Light[]>(START);
  const [touched, setTouched] = useState(false);
  const [hover, setHover] = useState<number | null>(null);
  const [said, setSaid] = useState<{ i: number; text: string } | null>(null);
  const [zs, setZs] = useState<{ id: number; i: number }[]>([]);
  const zid = useRef(0);
  const timers = useRef<ReturnType<typeof setTimeout>[]>([]);
  const target = useRef<Light[] | null>(null);
  const live = on && !reduce;

  useEffect(() => {
    if (live) svg.current?.unpauseAnimations();
    else svg.current?.pauseAnimations();
  }, [live]);

  const clear = () => {
    timers.current.forEach(clearTimeout);
    timers.current = [];
  };
  useEffect(() => clear, []);
  const later = (ms: number, run: () => void) => timers.current.push(setTimeout(run, ms));

  // A z drifts up from a window as its light goes out.
  const puff = useCallback(
    (i: number) => {
      if (reduce) return;
      const id = ++zid.current;
      setZs((z) => [...z, { id, i }]);
    },
    [reduce],
  );

  // A sequence still playing ends at once: when the house leaves the
  // screen, or when you reach in.
  const finish = () => {
    clear();
    if (target.current) setLights(target.current);
    target.current = null;
  };
  useEffect(() => {
    if (!on) finish();
    // finish only touches refs and setters.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [on]);

  const lightsRef = useRef(lights);
  useEffect(() => {
    lightsRef.current = lights;
  });

  const idleAwake = lights.includes("idle");

  // Put every idle tab to sleep, or wake them again.
  const toggle = () => {
    finish();
    const now = lightsRef.current;
    const sleeping = now.includes("idle");
    // Every idle tab goes to sleep; waking brings back the ones that were
    // up before.
    const next = now.map((l, i): Light => (sleeping ? (l === "idle" ? "asleep" : l) : START[i] === "idle" ? "idle" : l));
    const order = [...OUT_ORDER, ...TABS.map((_, i) => i).filter((i) => !OUT_ORDER.includes(i))];
    const moving = (sleeping ? order : [...order].reverse()).filter((i) => now[i] !== next[i]);
    if (reduce) {
      setLights(next);
      return;
    }
    // One window after another: slow going out, quick coming on.
    const step = sleeping ? 140 : 50;
    target.current = next;
    moving.forEach((i, n) =>
      later(n * step, () => {
        setLights((ls) => ls.map((l, j) => (j === i ? next[i] : l)));
        if (sleeping) puff(i);
      }),
    );
    later(moving.length * step, () => {
      target.current = null;
    });
  };
  const toggleRef = useRef(toggle);
  useEffect(() => {
    toggleRef.current = toggle;
  });

  // alt+shift+z anywhere on the page (components/page-keys.tsx) sends this.
  useEffect(() => {
    const run = () => {
      setTouched(true);
      toggleRef.current();
    };
    window.addEventListener("kennel:sleep", run);
    return () => window.removeEventListener("kennel:sleep", run);
  }, []);

  // By itself, out and on again, until someone touches it.
  useEffect(() => {
    if (!live || touched) return;
    const t = setTimeout(() => toggleRef.current(), idleAwake ? 2400 : 3800);
    return () => clearTimeout(t);
  }, [live, touched, idleAwake]);

  // One window: a sleeping tab wakes into its session, an idle one sleeps;
  // one working or waiting stays as it is, and says why.
  const sayFor = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(sayFor.current), []);
  const press = (i: number) => {
    setTouched(true);
    finish();
    const l = lightsRef.current[i];
    const next: Light = l === "asleep" ? "idle" : l === "idle" ? "asleep" : l;
    if (next !== l) setLights((ls) => ls.map((x, j) => (j === i ? next : x)));
    if (next === "asleep") puff(i);
    setSaid({ i, text: l === "asleep" ? "awake, same session" : LABEL[next] });
    clearTimeout(sayFor.current);
    sayFor.current = setTimeout(() => setSaid(null), 1800);
  };

  // The memory in use counts to each new total from wherever it is, so a
  // run of lights going out reads as one count down.
  const total = memory(lights);
  const mb = useMotionValue(total);
  const mbText = useTransform(mb, fmt);
  useEffect(() => {
    if (reduce) {
      mb.set(total);
      return;
    }
    const down = total < mb.get();
    const c = animate(mb, total, { duration: down ? 0.9 : 0.5, ease: down ? [0.45, 0, 0.25, 1] : [0.22, 1, 0.36, 1] });
    return () => c.stop();
  }, [total, reduce, mb]);
  const count = lights.filter(awake).length;

  // The windows are one stop for the tab key; the arrow keys move between
  // them (home and end jump to the first and last).
  const [focusAt, setFocusAt] = useState(0);
  const [focused, setFocused] = useState(false);
  const wins = useRef<(SVGGElement | null)[]>([]);
  const onKey = (e: React.KeyboardEvent, i: number) => {
    if (e.key === "Enter" || e.key === " ") {
      e.preventDefault();
      press(i);
      return;
    }
    const step: Record<string, number> = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: 4, ArrowUp: -4 };
    let next = i;
    if (e.key in step) next = i + step[e.key];
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = TABS.length - 1;
    else return;
    e.preventDefault();
    if (next < 0 || next >= TABS.length) return;
    setFocusAt(next);
    wins.current[next]?.focus();
  };

  const pointed = hover ?? (focused ? focusAt : null);
  const status = said ?? (pointed !== null ? { i: pointed, text: LABEL[lights[pointed]] } : null);

  return (
    <Band
      glow="sleep"
      side={
        <>
          {head}
          <div className="relative flex flex-col gap-1.5 px-6 py-5 sm:px-10">
            <Dashes className="absolute inset-x-0 top-0" />
            <p className="truncate font-term text-[13px] text-ash" aria-live="polite">
              {status ? (
                <>
                  <span className="text-chalk">{TABS[status.i].name}</span> · {status.text}
                </>
              ) : (
                <>
                  <span className="text-chalk">{count}</span> awake · <motion.span className="text-chalk tabular-nums">{mbText}</motion.span> MB
                </>
              )}
            </p>
            <p className="t-small">
              <span className="pointer-coarse:hidden">Click</span>
              <span className="hidden pointer-coarse:inline">Tap</span> a window, or press <Keys keys="alt+shift+z" />.
            </p>
          </div>
          {NOTES.map((n) => (
            <BandNote key={n.title} {...n} />
          ))}
        </>
      }
      art={
        <div className="flex w-full flex-col items-center">
          <Iso
            svgRef={(el) => {
              svg.current = el;
              ref.current = el;
            }}
            viewBox="-200 -266 482 516"
            label={`Kennel at night: a house with ${TABS.length} windows, one per tab, ${count} lit. Click a window to wake or sleep that tab.`}
            className="h-auto w-full max-w-[500px] select-none [--win-dark:color-mix(in_oklab,var(--foreground)_30%,var(--background))] [--win-ink:#0a0a0a] [--win-edge:color-mix(in_oklab,var(--foreground)_40%,var(--background))] [--win-lit:#fafafa] dark:[--win-dark:var(--background)] dark:[--win-edge:#fafafa]"
          >
            <defs>
              <filter id="lights-glow" x="-60%" y="-60%" width="220%" height="220%">
                <feGaussianBlur stdDeviation="5" />
              </filter>
            </defs>

            {/* The moon. */}
            <path
              d="M 226 -246 a 17 17 0 1 0 22 22 a 13 13 0 1 1 -22 -22 z"
              stroke={LINE}
              strokeLinejoin="round"
              fill={FACES[0]}
            />

            {/* The ground: a slab under the house. */}
            <g stroke={LINE} strokeLinejoin="round">
              <polygon
                fill={FACES[0]}
                points={poly([PLATE.x0, PLATE.y0, 0], [PLATE.x1, PLATE.y0, 0], [PLATE.x1, PLATE.y1, 0], [PLATE.x0, PLATE.y1, 0])}
              />
              <polygon
                fill={FACES[1]}
                points={poly([PLATE.x1, PLATE.y0, 0], [PLATE.x1, PLATE.y1, 0], [PLATE.x1, PLATE.y1, -PLATE.h], [PLATE.x1, PLATE.y0, -PLATE.h])}
              />
              <polygon
                fill={FACES[2]}
                points={poly([PLATE.x0, PLATE.y1, 0], [PLATE.x1, PLATE.y1, 0], [PLATE.x1, PLATE.y1, -PLATE.h], [PLATE.x0, PLATE.y1, -PLATE.h])}
              />
            </g>

            {/* The walls: the side, and the front up into its gable. */}
            <g stroke={LINE} strokeLinejoin="round">
              <polygon fill={FACES[1]} points={poly([W, 0, 0], [W, D, 0], [W, D, H], [W, 0, H])} />
              <polygon fill={FACES[2]} points={poly([0, D, 0], [W, D, 0], [W, D, H], [W / 2, D, RIDGE], [0, D, H])} />
            </g>

            {/* The meter on the side wall: the memory still in use, and its
                line down into the ground. */}
            <g stroke={LINE} strokeLinejoin="round">
              <polyline points={poly([W, (METER.y0 + METER.y1) / 2, METER.z0], [W, (METER.y0 + METER.y1) / 2, 0])} strokeDasharray="3 3" />
              <polygon
                fill={FACES[0]}
                points={poly([W, METER.y0, METER.z1], [W + METER.d, METER.y0, METER.z1], [W + METER.d, METER.y1, METER.z1], [W, METER.y1, METER.z1])}
              />
              <polygon
                fill={FACES[1]}
                points={poly([W + METER.d, METER.y0, METER.z1], [W + METER.d, METER.y1, METER.z1], [W + METER.d, METER.y1, METER.z0], [W + METER.d, METER.y0, METER.z0])}
              />
              <polygon
                fill={FACES[2]}
                points={poly([W, METER.y1, METER.z1], [W + METER.d, METER.y1, METER.z1], [W + METER.d, METER.y1, METER.z0], [W, METER.y1, METER.z0])}
              />
            </g>
            <g transform={onSide(W + METER.d, METER.y1, METER.z1)} stroke="none">
              <motion.text x={4} y={16} className="fill-chalk font-mono" fontSize={13}>
                {mbText}
              </motion.text>
              <text x={4} y={28} className="fill-ash font-mono" fontSize={7.5}>
                MB in use
              </text>
            </g>

            {/* The roof: two slopes, the side's fascia, and the front's
                barge boards over the gable. */}
            <g stroke={LINE} strokeLinejoin="round">
              <polygon
                fill={FACES[0]}
                points={poly([-EAVE, -EAVE, EAVE_Z], [-EAVE, D + EAVE, EAVE_Z], [W / 2, D + EAVE, RIDGE], [W / 2, -EAVE, RIDGE])}
              />
              <polygon
                fill={FACES[0]}
                points={poly([W / 2, -EAVE, RIDGE], [W / 2, D + EAVE, RIDGE], [W + EAVE, D + EAVE, EAVE_Z], [W + EAVE, -EAVE, EAVE_Z])}
              />
              <polygon
                fill={FACES[1]}
                points={poly(
                  [W + EAVE, -EAVE, EAVE_Z],
                  [W + EAVE, D + EAVE, EAVE_Z],
                  [W + EAVE, D + EAVE, EAVE_Z - FASCIA],
                  [W + EAVE, -EAVE, EAVE_Z - FASCIA],
                )}
              />
              <polygon
                fill={FACES[2]}
                points={poly(
                  [-EAVE, D + EAVE, EAVE_Z],
                  [W / 2, D + EAVE, RIDGE],
                  [W + EAVE, D + EAVE, EAVE_Z],
                  [W + EAVE, D + EAVE, EAVE_Z - FASCIA],
                  [W / 2, D + EAVE, RIDGE - FASCIA],
                  [-EAVE, D + EAVE, EAVE_Z - FASCIA],
                )}
              />
            </g>

            {/* The windows, drawn flat on the front in its own pixels. */}
            <g transform={onFront(0, D, H)}>
              {/* The round window up in the gable. */}
              <circle cx={(W / 2) * S} cy={-1.9 * S} r={15} stroke={LINE} fill="var(--win-dark)" />
              <path
                d={`M ${(W / 2) * S - 15} ${-1.9 * S} h 30 M ${(W / 2) * S} ${-1.9 * S - 15} v 30`}
                stroke={LINE}
              />

              {/* Light from the lit ones. */}
              <g filter="url(#lights-glow)" className="opacity-0 dark:opacity-100">
                {TABS.map((_, i) => {
                  const { u, v } = winAt(i);
                  return (
                    <rect
                      key={i}
                      x={u}
                      y={v}
                      width={WIN.w * S}
                      height={WIN.h * S}
                      fill="var(--win-lit)"
                      style={{
                        opacity: awake(lights[i]) ? 0.45 : 0,
                        transition: awake(lights[i]) ? "opacity 220ms ease" : "opacity 900ms cubic-bezier(0.45,0,0.25,1)",
                      }}
                    />
                  );
                })}
              </g>

              {TABS.map((t, i) => {
                const { u, v } = winAt(i);
                const l = lights[i];
                const lit = awake(l);
                const w = WIN.w * S;
                const h = WIN.h * S;
                const hot = pointed === i;
                return (
                  <g
                    key={t.name}
                    ref={(el) => {
                      wins.current[i] = el;
                    }}
                    role="button"
                    tabIndex={i === focusAt ? 0 : -1}
                    aria-label={`${t.name}, ${LABEL[l]}`}
                    className="cursor-pointer outline-none"
                    transform={`translate(${u} ${v})`}
                    onPointerEnter={() => setHover(i)}
                    onPointerLeave={() => setHover((x) => (x === i ? null : x))}
                    onFocus={(e) => {
                      setFocusAt(i);
                      // Only a keyboard's focus names the tab; a click's
                      // would stay after the pointer leaves.
                      setFocused(e.currentTarget.matches(":focus-visible"));
                    }}
                    onBlur={() => setFocused(false)}
                    onClick={() => press(i)}
                    onKeyDown={(e) => onKey(e, i)}
                  >
                    {/* The window's cell, gaps and all: an invisible hit area,
                        so a finger on a phone, where the house is drawn
                        small, doesn't have to land on the glass. */}
                    <rect
                      x={(-WIN.gx / 2) * S}
                      y={(-WIN.gz / 2) * S}
                      width={(WIN.w + WIN.gx) * S}
                      height={(WIN.h + WIN.gz) * S}
                      fill="transparent"
                      stroke="none"
                    />
                    {/* The sill. */}
                    <path d={`M -2 ${h + 2.5} H ${w + 2}`} stroke={LINE} strokeLinecap="round" />
                    <rect
                      width={w}
                      height={h}
                      rx={1.5}
                      fill={lit ? "var(--win-lit)" : "var(--win-dark)"}
                      stroke={hot ? "var(--foreground)" : lit ? "var(--win-edge)" : LINE}
                      strokeWidth={hot ? 1.5 : 1}
                      style={{
                        transition: lit ? "fill 220ms ease, stroke 150ms ease" : "fill 900ms cubic-bezier(0.45,0,0.25,1), stroke 150ms ease",
                      }}
                    />
                    {/* Dark: the frame's cross. Lit: what the tab is doing. */}
                    <path
                      d={`M ${w / 2} 0 V ${h} M 0 ${h / 2} H ${w}`}
                      stroke={LINE}
                      style={{ opacity: lit ? 0 : 1, transition: "opacity 600ms ease" }}
                    />
                    <g
                      stroke="var(--win-ink)"
                      strokeWidth={1.4}
                      strokeLinecap="round"
                      strokeLinejoin="round"
                      style={{ opacity: lit ? 1 : 0, transition: lit ? "opacity 220ms ease" : "opacity 300ms ease" }}
                    >
                      {l === "working" ? (
                        <g transform="translate(8 8.5)">
                          <path d="M 0 -3.4 A 3.4 3.4 0 1 1 -3.4 0">
                            <animateTransform attributeName="transform" type="rotate" from="0" to="360" dur="1s" repeatCount="indefinite" />
                          </path>
                        </g>
                      ) : l === "waiting" ? (
                        <g transform="translate(8 8.5)">
                          <circle r={3.6} />
                          <circle r={1.3} fill="var(--win-ink)" stroke="none" />
                        </g>
                      ) : (
                        <path d="M 5 5.5 l 3.2 3 -3.2 3 M 10.5 12 h 5" />
                      )}
                    </g>
                    {/* Waiting on you: the window calls, a ring around it. */}
                    {l === "waiting" && (
                      <rect x={-3.5} y={-3.5} width={w + 7} height={h + 7} rx={3} stroke="var(--foreground)" strokeWidth={1}>
                        <animate attributeName="opacity" values="0.9;0;0.9" dur="2s" repeatCount="indefinite" />
                      </rect>
                    )}
                  </g>
                );
              })}
            </g>

            {/* A z drifting up from each light as it goes out. */}
            <AnimatePresence>
              {zs.map(({ id, i }) => {
                const { u, v } = winAt(i);
                const [sx, sy] = xy(u / S + WIN.w - 0.2, D, H - v / S);
                return (
                  <motion.g
                    key={id}
                    initial={{ opacity: 0, x: sx, y: sy }}
                    animate={{ opacity: [0, 1, 1, 0], x: sx + 10, y: sy - 26 }}
                    transition={{ duration: 1.6, ease: "easeOut" }}
                    onAnimationComplete={() => setZs((z) => z.filter((q) => q.id !== id))}
                    className="pointer-events-none fill-ash font-mono"
                  >
                    <text fontSize={9}>z</text>
                    <text x={6} y={-7} fontSize={7}>
                      z
                    </text>
                  </motion.g>
                );
              })}
            </AnimatePresence>
          </Iso>
          <p className="t-label mt-1 self-end text-smoke">example figures, not a measurement</p>
        </div>
      }
    />
  );
}
