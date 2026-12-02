"use client";

import { animate, AnimatePresence, motion, useMotionValue, useTransform } from "motion/react";
import { useEffect, useRef, useState } from "react";
import { Band, BandNote } from "@/components/ui/band";
import { Dashes } from "@/components/ui/frame";
import { Box, FACES, Iso, LINE, onFront, p, poly } from "@/components/ui/iso";
import { Keys } from "@/components/ui/keys";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";

// Every tab a mailbox on a post. Claude and Codex say when they finish or
// need an answer, and that tab's flag goes up. alt+u (here and in the app)
// opens the one that has waited longest: its door drops, its question rises
// out as a letter, and once answered it goes back to work. Work keeps
// finishing while it's on screen; until you touch it, it answers by itself.

type Status = "working" | "done" | "waiting";
type Row = { status: Status; since: number; text: string };

const NAMES = ["rate limiter", "fix login 500", "hero copy", "ws leak", "release notes"];
// Seconds on the story's clock; each step moves it on 45 s, so the waits
// read like a real afternoon.
const T0 = 300;
const STEP = 45;
const TICK = 2600;
const OPEN_MS = 2600;

const START: Row[] = [
  { status: "waiting", since: T0 - 250, text: "“Allow edits to src/routes.rs?”" },
  { status: "done", since: T0 - 130, text: "14 tests pass" },
  { status: "waiting", since: T0 - 70, text: "“Which headline should I use?”" },
  { status: "working", since: T0, text: "" },
  { status: "working", since: T0, text: "" },
];
// What each tab says next when its turn ends, in turn.
const SAYS: { status: Status; text: string }[][] = [
  [
    { status: "done", text: "Added a limit of 10 a minute to /login" },
    { status: "waiting", text: "“Use the same limit for /signup?”" },
  ],
  [{ status: "waiting", text: "“Should a stale cookie sign you out?”" }],
  [
    { status: "done", text: "Wrote three headlines in hero.tsx" },
    { status: "waiting", text: "“Which headline should I use?”" },
  ],
  [
    { status: "waiting", text: "“Run the load test now?”" },
    { status: "done", text: "Sockets now close after 30 s idle" },
  ],
  [
    { status: "done", text: "Wrote the notes for 0.9" },
    { status: "waiting", text: "“Mention the new keys?”" },
  ],
];

const ago = (s: number) => (s < 60 ? "now" : `${Math.floor(s / 60)}m`);
// Who alt+u goes to: the longest waiting, else the longest finished.
function next(rows: Row[]) {
  for (const want of ["waiting", "done"] as const) {
    let best = -1;
    rows.forEach((r, i) => {
      if (r.status === want && (best < 0 || r.since < rows[best].since)) best = i;
    });
    if (best >= 0) return best;
  }
  return -1;
}

// The mailboxes: a row going down-right, each long front to back, on a
// post, with its door on the front and its flag on the right side.
const S = 15;
const GAP = 3.6;
const BW = 1.7;
const BD = 4.6;
const ZB = 2.6;
const R = BW / 2; // the round top's radius
const ZS = ZB + 0.6; // where the walls end and the round top starts
const ZT = ZS + R;
const at = (k: number) => ({ x0: k * GAP, x1: k * GAP + BW });
const DOOR = { inset: 0.24, b: ZB + 0.16, side: ZS - ZB - 0.16 };
const PLATE = { x0: -1.4, x1: 4 * GAP + BW + 1.6, y0: -1.2, y1: BD + 1.4, h: 0.4 };
// Where an opened mailbox's letter floats.
const LETTER = { w: 2.4, d: 1.7, z: ZT + 2.2 };

// A round-topped outline in a plane y = const, as points (x, z): the bottom,
// up one side, over the top in a half circle, down the other.
function arch(x0: number, x1: number, zb: number, zs: number, n = 12) {
  const r = (x1 - x0) / 2;
  const pts: [number, number][] = [[x0, zb]];
  for (let i = 0; i <= n; i++) {
    const t = Math.PI - (i / n) * Math.PI;
    pts.push([x0 + r + r * Math.cos(t), zs + r * Math.sin(t)]);
  }
  pts.push([x1, zb]);
  return pts;
}
// The convex hull of points on screen, for the silhouette of a round top.
function hull(pts: [number, number][]) {
  const s = [...pts].sort((a, b) => a[0] - b[0] || a[1] - b[1]);
  const cross = (o: number[], a: number[], b: number[]) => (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
  const half = (list: [number, number][]) => {
    const h: [number, number][] = [];
    for (const q of list) {
      while (h.length >= 2 && cross(h[h.length - 2], h[h.length - 1], q) <= 0) h.pop();
      h.push(q);
    }
    h.pop();
    return h;
  };
  return [...half(s), ...half([...s].reverse())].map((q) => q.join(",")).join(" ");
}

const xy = (x: number, y: number, z: number) => p(x, y, z).split(",").map(Number) as [number, number];
const shift = (dx: number, dy: number, dz: number) => ({ x: (dx - dy) * 0.866 * S, y: (dx + dy) * 0.5 * S - dz * S });
// Text on a box's top, reading from its front to its back.
const onTopBack = (x: number, y: number, z: number) => {
  const [e, f] = xy(x, y, z);
  return `matrix(0.866 -0.5 0.866 0.5 ${e} ${f})`;
};

const NOTES = [
  {
    title: "Never read off the screen",
    text: "Claude and Codex report it themselves. Other agents get it from their bell, the notifications they ask for and their output; one that asks without a bell shows as finished. Tried with a stand-in agent so far. No hooks.",
  },
  {
    title: "What it asks",
    text: "A waiting Claude tab says what it wants, like “Run git push --force”, when its transcript is clear.",
  },
  {
    title: "Done, or stopped on an error",
    text: "A turn that finished while you looked elsewhere puts a blue dot on its row until you look. One that ends on an error says so and waits on you.",
  },
  {
    title: "Two sounds of its own",
    text: "Three rising marimba notes when a turn finishes out of sight, two when a tab needs you, the same on every system. In testing: nobody has heard Kennel play them yet.",
  },
  { title: "Everything that happened", keys: "alt+i", text: "Every finish, question, failure and sleep, newest first." },
  {
    title: "A reminder, or a snooze",
    keys: "alt+shift+s",
    text: "A tab still waiting after 20 minutes, or the time you set, sends one more notification. Snooze one to let it wait, even across a restart.",
  },
];

export function Mailboxes({ head }: { head: React.ReactNode }) {
  const [ref, on] = useVisible<SVGSVGElement>();
  const svg = useRef<SVGSVGElement | null>(null);
  const reduce = usePrefersReducedMotion();
  const [rows, setRows] = useState(START);
  const [clock, setClock] = useState(T0);
  const [open, setOpen] = useState<number | null>(null);
  const [hover, setHover] = useState<number | null>(null);
  const [touched, setTouched] = useState(false);
  const said = useRef(NAMES.map(() => 0));
  const turn = useRef(3);
  const shut = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(shut.current), []);
  const live = on && !reduce;

  useEffect(() => {
    if (live) svg.current?.unpauseAnimations();
    else svg.current?.pauseAnimations();
  }, [live]);

  const state = useRef({ rows, clock, open });
  useEffect(() => {
    state.current = { rows, clock, open };
  });

  // Open one: its letter rises, then it's answered and goes back to work.
  const openBox = (k: number) => {
    const { rows: rs, clock: c } = state.current;
    if (k < 0 || rs[k].status === "working") return;
    clearTimeout(shut.current);
    setOpen(k);
    shut.current = setTimeout(() => {
      setOpen(null);
      setRows((r) => r.map((x, i) => (i === k ? { status: "working", since: c, text: "" } : x)));
    }, OPEN_MS);
  };
  const jump = () => openBox(next(state.current.rows));
  const jumpRef = useRef(jump);
  useEffect(() => {
    jumpRef.current = jump;
  });

  // alt+u anywhere on the page (components/page-keys.tsx) sends this.
  useEffect(() => {
    const run = () => {
      setTouched(true);
      jumpRef.current();
    };
    window.addEventListener("kennel:needs", run);
    return () => window.removeEventListener("kennel:needs", run);
  }, []);

  // While on screen, work keeps finishing, one tab at a time; until you
  // touch it, it answers the longest waiting itself now and then.
  useEffect(() => {
    if (!live || open !== null) return;
    const t = setTimeout(() => {
      const { rows: rs, clock: c } = state.current;
      const waiting = rs.filter((r) => r.status !== "working").length;
      if (!touched && (waiting >= 3 || !rs.some((r) => r.status === "working"))) {
        jumpRef.current();
        return;
      }
      let tab = -1;
      for (let k = 1; k <= rs.length; k++) {
        const i = (turn.current + k) % rs.length;
        if (rs[i].status === "working") {
          tab = i;
          break;
        }
      }
      if (tab < 0) return;
      turn.current = tab;
      const lines = SAYS[tab];
      const say = lines[said.current[tab]++ % lines.length];
      const at2 = c + STEP;
      setClock(at2);
      setRows(rs.map((r, i) => (i === tab ? { ...say, since: at2 } : r)));
    }, TICK);
    return () => clearTimeout(t);
  }, [live, open, touched, rows]);

  // The last letter's words stay while it fades out.
  const [shown, setShown] = useState("");
  if (open !== null && rows[open].text && shown !== rows[open].text) setShown(rows[open].text);
  const waiting = rows.filter((r) => r.status === "waiting").length;
  const working = rows.filter((r) => r.status === "working").length;
  const describe = (i: number) => {
    const r = rows[i];
    if (r.status === "working") return "working";
    return `${r.status === "waiting" ? "waiting" : "done"} ${ago(clock - r.since)}`;
  };

  return (
    <Band
      glow="needs"
      side={
        <>
          {head}
          <div className="relative flex flex-col gap-1.5 px-6 py-5 sm:px-10">
            <Dashes className="absolute inset-x-0 top-0" />
            <p className="truncate font-term text-[13px] text-ash" aria-live="polite">
              {open !== null ? (
                <>
                  <span className="text-chalk">{NAMES[open]}</span> · {describe(open)}
                </>
              ) : hover !== null ? (
                <>
                  <span className="text-chalk">{NAMES[hover]}</span> · {describe(hover)}
                </>
              ) : (
                <>
                  <span className="text-chalk">{waiting}</span> waiting · <span className="text-chalk">{working}</span> working
                </>
              )}
            </p>
            {/* The hint, or the opened tab's question in its place: one
                cell, so swapping them never moves what's under it. */}
            <div className="grid">
              <p
                className="t-small [grid-area:1/1] transition-opacity duration-200"
                style={{ opacity: open === null ? 1 : 0 }}
                aria-hidden={open !== null}
              >
                Press <Keys keys="alt+u" /> for the one that waited longest.
              </p>
              <p
                className="t-small text-chalk [grid-area:1/1] transition-opacity duration-200"
                style={{ opacity: open === null ? 0 : 1 }}
                aria-hidden={open === null}
              >
                {shown}
              </p>
            </div>
          </div>
          {NOTES.map((n) => (
            <BandNote key={n.title} {...n} />
          ))}
        </>
      }
      art={
        <Iso
          svgRef={(el) => {
            svg.current = el;
            ref.current = el;
          }}
          viewBox="-112 -96 378 292"
          label={`${NAMES.length} tabs as mailboxes; ${waiting} have their flag up, waiting on you. Alt+U opens the one that has waited longest.`}
          className="h-auto w-full max-w-[640px] select-none"
        >
          {/* The ground. */}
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

          {NAMES.map((name, k) => (
            <Mailbox
              key={name}
              k={k}
              name={name}
              status={rows[k].status}
              open={open === k}
              hot={hover === k}
              reduce={reduce}
              onEnter={() => setHover(k)}
              onLeave={() => setHover((h) => (h === k ? null : h))}
              onPress={() => {
                setTouched(true);
                openBox(k);
              }}
            />
          ))}

          {/* The opened one's letter, floating over it. */}
          <AnimatePresence>
            {open !== null && <Letter key={`${open}-${clock}`} k={open} reduce={reduce} />}
          </AnimatePresence>
        </Iso>
      }
    />
  );
}

function Mailbox({
  k,
  name,
  status,
  open,
  hot,
  reduce,
  onEnter,
  onLeave,
  onPress,
}: {
  k: number;
  name: string;
  status: Status;
  open: boolean;
  hot: boolean;
  reduce: boolean;
  onEnter: () => void;
  onLeave: () => void;
  onPress: () => void;
}) {
  const { x0, x1 } = at(k);
  const xc = (x0 + x1) / 2;
  const up = status === "waiting" && !open;

  // The flag: an arm hinged on the right side, down along the box, up when
  // the tab waits on you.
  const phi = useMotionValue(up ? 90 : 0);
  useEffect(() => {
    const c = animate(phi, up ? 90 : 0, reduce ? { duration: 0 } : { type: "spring", bounce: up ? 0.5 : 0.2, duration: 0.6 });
    return () => c.stop();
  }, [up, reduce, phi]);
  const XF = x1 + 0.06;
  const HY = 0.9;
  const HZ = ZB + 0.4;
  const arm = (f: number) => {
    const r = (f * Math.PI) / 180;
    const a = [Math.cos(r), Math.sin(r)];
    const n = [-Math.sin(r), Math.cos(r)];
    const L = 1.7;
    const A = [HY + a[0] * (L - 0.9), HZ + a[1] * (L - 0.9)];
    const E = [HY + a[0] * L, HZ + a[1] * L];
    return {
      stick: `M ${p(XF, HY, HZ).replace(",", " ")} L ${p(XF, A[0], A[1]).replace(",", " ")}`,
      plate: poly([XF, A[0], A[1]], [XF, E[0], E[1]], [XF, E[0] + n[0] * 0.65, E[1] + n[1] * 0.65], [XF, A[0] + n[0] * 0.65, A[1] + n[1] * 0.65]),
    };
  };
  const stick = useTransform(phi, (f) => arm(f).stick);
  const plate = useTransform(phi, (f) => arm(f).plate);

  // The door, hinged at the bottom, drops open toward you.
  const theta = useMotionValue(open ? 80 : 0);
  useEffect(() => {
    const c = animate(theta, open ? 80 : 0, reduce ? { duration: 0 } : { type: "spring", bounce: open ? 0.35 : 0, duration: 0.5 });
    return () => c.stop();
  }, [open, reduce, theta]);
  const dx0 = x0 + DOOR.inset;
  const dx1 = x1 - DOOR.inset;
  const doorArch = arch(dx0, dx1, 0, DOOR.side);
  const door = useTransform(theta, (t) => {
    const r = (t * Math.PI) / 180;
    return doorArch.map(([x, h]) => p(x, BD + h * Math.sin(r), DOOR.b + h * Math.cos(r))).join(" ");
  });
  const hole = doorArch.map(([x, h]) => p(x, BD, DOOR.b + h)).join(" ");
  const markOn = useTransform(theta, [0, 25], [1, 0]);
  const outline = arch(x0, x1, ZB, ZS);
  const front = outline.map(([x, z]) => p(x, BD, z)).join(" ");
  const body = hull([0, BD].flatMap((y) => outline.map(([x, z]) => xy(x, y, z))));

  const DW = (dx1 - dx0) * S;
  const DH = (DOOR.side + (dx1 - dx0) / 2) * S;

  return (
    <g
      role="button"
      tabIndex={0}
      aria-label={`${name}, ${status === "waiting" ? "waiting on you" : status}`}
      className="cursor-pointer outline-none"
      onPointerEnter={onEnter}
      onPointerLeave={onLeave}
      onFocus={(e) => e.currentTarget.matches(":focus-visible") && onEnter()}
      onBlur={onLeave}
      onClick={onPress}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          e.preventDefault();
          onPress();
        }
      }}
    >
      {/* The post. */}
      <Box from={[xc - 0.18, BD / 2 + 0.2, 0]} to={[xc + 0.18, BD / 2 + 0.56, ZB]} />

      {/* The box: a round top over straight walls, its right wall, and the
          front with the door. */}
      <polygon points={body} fill={FACES[0]} stroke={hot ? "var(--foreground)" : LINE} strokeWidth={hot ? 1.5 : 1} strokeLinejoin="round" />
      <polygon points={poly([x1, 0, ZS], [x1, BD, ZS], [x1, BD, ZB], [x1, 0, ZB])} fill={FACES[1]} stroke={LINE} strokeLinejoin="round" />
      <polygon points={front} fill={FACES[2]} stroke={hot ? "var(--foreground)" : LINE} strokeWidth={hot ? 1.5 : 1} strokeLinejoin="round" />
      <text transform={onTopBack(xc, BD - 0.35, ZT)} y={2.5} className="fill-ash font-mono" fontSize={7} stroke="none">
        {name}
      </text>

      {/* The door's hole, the door, and on it what the tab is doing. */}
      <polygon points={hole} fill="color-mix(in oklab, var(--foreground) 22%, var(--background))" stroke={LINE} strokeLinejoin="round" />
      <motion.polygon points={door} fill={FACES[2]} stroke={LINE} strokeLinejoin="round" />
      <motion.g transform={onFront(dx0, BD, DOOR.b + DH / S)} style={{ opacity: markOn }}>
        <g transform={`translate(${DW / 2} ${DH * 0.55})`} stroke="var(--foreground)" strokeWidth={1.3} strokeLinecap="round">
          {status === "working" ? (
            <path d="M 0 -3.6 A 3.6 3.6 0 1 1 -3.6 0" fill="none">
              <animateTransform attributeName="transform" type="rotate" from="0" to="360" dur="1s" repeatCount="indefinite" />
            </path>
          ) : status === "waiting" ? (
            <>
              <circle r={3.8} fill="none" />
              <circle r={1.4} fill="var(--foreground)" stroke="none" />
            </>
          ) : (
            <circle r={1.8} fill="var(--foreground)" stroke="none" />
          )}
        </g>
      </motion.g>

      {/* The flag. */}
      <motion.path d={stick} stroke={LINE} strokeWidth={1.5} strokeLinecap="round" />
      <motion.polygon
        points={plate}
        stroke={up ? "var(--foreground)" : LINE}
        fill={up ? "var(--foreground)" : FACES[1]}
        strokeLinejoin="round"
        style={{ transition: "fill 200ms ease, stroke 200ms ease" }}
      />
    </g>
  );
}

// The letter: out of the door and up over the box, flat, with a dashed
// line down to where it came from.
function Letter({ k, reduce }: { k: number; reduce: boolean }) {
  const { x0, x1 } = at(k);
  const xc = (x0 + x1) / 2;
  const y = BD - 1.4;
  const { w, d, z } = LETTER;
  const lx0 = xc - w / 2;
  const ly0 = y - d / 2;
  const from = shift(0, BD - 0.6 - y, DOOR.b + 0.5 - z);
  return (
    <motion.g
      initial={reduce ? { opacity: 0 } : { opacity: 0, ...from, scale: 0.6 }}
      animate={{ opacity: 1, x: 0, y: 0, scale: 1 }}
      exit={reduce ? { opacity: 0 } : { opacity: 0, ...from, scale: 0.6, transition: { duration: 0.35, ease: "easeIn" } }}
      transition={{ type: "spring", bounce: 0.25, duration: 0.7, delay: reduce ? 0 : 0.15 }}
      style={{ transformBox: "fill-box", transformOrigin: "center" }}
      className="pointer-events-none"
    >
      <polyline points={poly([xc, y, z - 0.1], [xc, y, ZT + 0.2])} stroke={LINE} strokeDasharray="3 3" />
      <polygon
        points={poly([lx0, ly0, z], [lx0 + w, ly0, z], [lx0 + w, ly0 + d, z], [lx0, ly0 + d, z])}
        fill="color-mix(in oklab, var(--foreground) 10%, var(--background))"
        stroke="var(--foreground)"
        strokeWidth={1.5}
        strokeLinejoin="round"
      />
      <polyline
        points={poly([lx0, ly0, z], [lx0 + w / 2, ly0 + d * 0.55, z], [lx0 + w, ly0, z])}
        stroke="var(--foreground)"
        strokeLinejoin="round"
      />
    </motion.g>
  );
}
