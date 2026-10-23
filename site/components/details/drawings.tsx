"use client";

import { motion } from "motion/react";
import { useEffect, useState } from "react";
import { Box, FACES, Iso, LINE, onFront, onTop, p, poly } from "@/components/ui/iso";

// One small line drawing per small thing, all at the same scale. Each rests
// showing the thing done; `run` counts plays, and each new one plays its
// one live bit into that resting state (0: never played, so no motion).

const S = 15;
const VIEW = "-120 -78 240 150";
const LIT = "var(--foreground)";
const DIM = "color-mix(in oklab, var(--foreground) 10%, transparent)";
const shift = (dx: number, dy: number, dz: number) => ({
  x: (dx - dy) * 0.866 * S,
  y: (dx + dy) * 0.5 * S - dz * S,
});
const xy = (x: number, y: number, z: number) => p(x, y, z).split(",").map(Number) as [number, number];
// Text standing on a face that looks down-right (x constant).
const onSide = (x: number, y: number, z: number) => {
  const [e, f] = xy(x, y, z);
  return `matrix(0.866 -0.5 0 1 ${e} ${f})`;
};
const ease = [0.22, 1, 0.36, 1] as const;

type Props = { run: number; live?: boolean };

// Moves a drawing so its middle sits at the view's middle.
function At({ x, y, children }: { x: number; y: number; children: React.ReactNode }) {
  return <g transform={`translate(${x} ${y})`}>{children}</g>;
}

function Txt({
  at,
  size = 6.5,
  tone = "ash",
  children,
}: {
  at: string;
  size?: number;
  tone?: "ash" | "chalk" | "smoke";
  children: React.ReactNode;
}) {
  return (
    <text transform={at} className={`font-mono ${tone === "chalk" ? "fill-chalk" : tone === "smoke" ? "fill-smoke" : "fill-ash"}`} fontSize={size} stroke="none">
      {children}
    </text>
  );
}

// A flat rectangle on the top of something at height z.
const top = (x0: number, y0: number, x1: number, y1: number, z: number) => poly([x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]);

// ---------- plan limits: two meters, filling to where they are ----------

const BLOCK = { l: 0.9, gap: 0.16, d: 1.15, h: 0.45 };
const METERS = [
  { name: "5h", y: 0, used: 0.42 },
  { name: "week", y: 2.3, used: 0.18 },
];
const N = 10;

export function Limits({ run }: Props) {
  return (
    <Iso viewBox={VIEW} label="Two meters: Claude's five-hour limit at 42%, and the week's at 18%.">
      <At x={-48} y={-12}>
        {METERS.map((m) => (
          <g key={m.name}>
            <Txt at={onTop(-2.1, m.y + 0.82, 0)}>{m.name}</Txt>
            {Array.from({ length: N }, (_, k) => {
              const x = k * (BLOCK.l + BLOCK.gap);
              const fill = Math.max(0, Math.min(1, m.used * N - k));
              return (
                <g key={k}>
                  <Box from={[x, m.y, 0]} to={[x + BLOCK.l, m.y + BLOCK.d, BLOCK.h]} />
                  {fill > 0 && (
                    <motion.polygon
                      key={run}
                      points={top(x, m.y, x + BLOCK.l * fill, m.y + BLOCK.d, BLOCK.h)}
                      fill={LIT}
                      stroke={LIT}
                      initial={run ? { opacity: 0 } : false}
                      animate={{ opacity: 1 }}
                      transition={{ duration: 0.18, delay: 0.15 + k * 0.09 + m.y * 0.05 }}
                    />
                  )}
                </g>
              );
            })}
          </g>
        ))}
        <Txt at={onTop(0, 4.75, 0)} tone="smoke">
          resets 14:00
        </Txt>
      </At>
    </Iso>
  );
}

// ---------- overnight: the limit resets at 2am and kennel types on ----------

const WORD = "continue";

export function Overnight({ run }: Props) {
  const W = 9.4;
  const D = 6.2;
  return (
    <Iso viewBox={VIEW} label="Past midnight, the limit resets at 02:00 and kennel types continue.">
      {/* The moon. */}
      <path d="M 92 -40 a 11 11 0 1 0 14 14 a 8.5 8.5 0 1 1 -14 -14 z" stroke={LINE} strokeLinejoin="round" fill={FACES[0]} />
      <At x={-2} y={-28}>
        <Box from={[0, 0, 0]} to={[W, D, 0.5]} />
        <g stroke={LINE}>
          <polyline points={poly([0.3, 1.3, 0.5], [W - 0.3, 1.3, 0.5])} />
        </g>
        <Txt at={onTop(0.6, 1.0, 0.5)} size={6}>
          02:00
        </Txt>
        <Txt at={onTop(0.6, 2.4, 0.5)}>usage limit reached</Txt>
        <Txt at={onTop(0.6, 3.5, 0.5)} tone="smoke">
          resets 02:00
        </Txt>
        <Typing key={run} run={run} />
      </At>
    </Iso>
  );
}

// "continue", typed a letter at a time on each play, then the agent works.
function Typing({ run }: Props) {
  const [typed, setTyped] = useState(run ? 0 : WORD.length);
  useEffect(() => {
    if (!run) return;
    let n = 0;
    const t = setInterval(() => {
      n += 1;
      setTyped(n);
      if (n >= WORD.length) clearInterval(t);
    }, 85);
    return () => clearInterval(t);
  }, [run]);
  const done = typed >= WORD.length;
  return (
    <>
      <g transform={onTop(0.6, 4.75, 0.5)}>
        <text className="fill-chalk font-mono" fontSize={7} stroke="none">
          {"> "}
          {WORD.slice(0, typed)}
        </text>
        {/* The caret, after what's typed. */}
        <rect x={8.4 + typed * 4.2} y={-6} width={3.6} height={7} fill={LIT} opacity={done ? 0 : 1} />
      </g>
      <g style={{ opacity: done ? 1 : 0, transition: "opacity 250ms ease" }}>
        <Txt at={onTop(0.6, 5.85, 0.5)}>working</Txt>
      </g>
    </>
  );
}

// ---------- queue: messages lined up in front of the window ----------

const CARD = { x0: 1.4, x1: 6.8, d: 1.15, h: 0.3 };
const LINEUP = ["add a test", "update docs", "open a pr"];
const slot = (k: number) => 6.3 + k * 1.55;

export function Queue({ run }: Props) {
  const playing = run > 0;
  return (
    <Iso viewBox={VIEW} label="Messages queued in front of kennel's window; the first goes in as the turn ends.">
      <At x={-6} y={-46}>
        {/* The window, its pane's last line, and the spinner of the turn. */}
        <Box from={[0, 0, 0]} to={[8.2, 5, 0.45]} />
        <g stroke={LINE}>
          <polyline points={poly([0.3, 1.2, 0.45], [7.9, 1.2, 0.45])} />
        </g>
        <Txt at={onTop(0.5, 0.92, 0.45)} size={6}>
          kennel
        </Txt>
        <g stroke={LINE} strokeLinecap="round">
          <polyline points={poly([0.8, 2.1, 0.45], [5.6, 2.1, 0.45])} />
          <polyline points={poly([0.8, 2.85, 0.45], [4.2, 2.85, 0.45])} />
        </g>
        <motion.g
          key={`in-${run}`}
          initial={playing ? { opacity: 0 } : false}
          animate={{ opacity: 1 }}
          transition={{ delay: 0.75, duration: 0.3 }}
        >
          <Txt at={onTop(0.8, 4.05, 0.45)} tone="chalk" size={6.5}>
            {"> "}
            {LINEUP[0]}
          </Txt>
        </motion.g>

        {/* The queue, first in line nearest the window. On a play the
            first goes in and the rest step up, a new one joining at the
            back, which leaves it as it was. */}
        {(playing ? LINEUP : LINEUP.slice(1)).map((m, k) => {
          const going = playing && k === 0;
          const from = playing ? k : k;
          const to = playing ? k - 1 : k;
          const y = slot(from);
          const moved = shift(0, slot(to) - slot(from), 0);
          return (
            <motion.g
              key={`${run}-${m}`}
              initial={playing ? { x: 0, y: 0, opacity: k === LINEUP.length - 1 ? 0 : 1 } : false}
              animate={
                going
                  ? { x: shift(0, 3.2 - y, 0.5).x, y: shift(0, 3.2 - y, 0.5).y, opacity: 0 }
                  : { x: moved.x, y: moved.y, opacity: 1 }
              }
              transition={
                going
                  ? { duration: 0.6, ease, opacity: { delay: 0.35, duration: 0.25 } }
                  : { type: "spring", bounce: 0.2, duration: 0.55, delay: 0.25 + k * 0.06 }
              }
            >
              <Box from={[CARD.x0, y, 0]} to={[CARD.x1, y + CARD.d, CARD.h]} />
              <Txt at={onTop(CARD.x0 + 0.35, y + 0.82, CARD.h)} tone={k === (playing ? 1 : 0) ? "chalk" : "ash"} size={6}>
                {m}
              </Txt>
            </motion.g>
          );
        })}
      </At>
    </Iso>
  );
}

// ---------- branches: main, and a worktree lifted off it ----------

export function Branches({ run }: Props) {
  const playing = run > 0;
  const RISE = 2.4;
  return (
    <Iso viewBox={VIEW} label="A branch forks off main onto a worktree of its own.">
      <At x={-36} y={-6}>
        {/* The worktree, behind and above main, and its drops. */}
        <motion.g
          key={`wt-${run}`}
          initial={playing ? { ...shift(0, 0, -RISE), opacity: 0 } : false}
          animate={{ x: 0, y: 0, opacity: 1 }}
          transition={{ type: "spring", bounce: 0.2, duration: 0.7, delay: 0.35 }}
        >
          <g stroke={LINE} strokeDasharray="3 3" strokeOpacity={0.8}>
            <polyline points={poly([9, -1.6, RISE], [9, -1.6, 0])} />
            <polyline points={poly([3.8, -1.6, RISE], [3.8, -1.6, 0])} />
          </g>
          <Box from={[3.8, -4.6, RISE]} to={[9, -1.6, RISE + 0.3]} />
          <Txt at={onTop(5.6, -1.95, RISE + 0.3)} tone="chalk" size={6}>
            fix/login
          </Txt>
        </motion.g>

        {/* main. */}
        <Box from={[0, 0, 0]} to={[9, 3, 0.3]} />
        <Txt at={onTop(0.4, 2.55, 0.3)} size={6}>
          main
        </Txt>
        <g stroke={LIT} strokeLinecap="round" strokeWidth={1.4}>
          <polyline points={poly([0.6, 1.3, 0.3], [8.4, 1.3, 0.3])} />
        </g>
        {[1.4, 2.9, 5.6, 7.6].map((x) => (
          <ellipse key={x} transform={onTop(x, 1.3, 0.3)} rx={3} ry={3} fill="var(--background)" stroke={LIT} strokeWidth={1.4} />
        ))}

        {/* The branch: up off main and along the worktree. */}
        <motion.path
          key={`br-${run}`}
          d={`M ${p(2.9, 1.3, 0.3)} C ${p(2.9, -0.6, 0.3)} ${p(4.6, -1.2, RISE + 0.3)} ${p(4.8, -3.1, RISE + 0.3)} L ${p(8.4, -3.1, RISE + 0.3)}`}
          stroke={LIT}
          strokeWidth={1.4}
          strokeLinecap="round"
          initial={playing ? { pathLength: 0 } : false}
          animate={{ pathLength: 1 }}
          transition={{ duration: 0.8, ease, delay: 0.6 }}
        />
        <g transform={onTop(6.8, -3.1, RISE + 0.3)}>
          <motion.ellipse
            key={`tip-${run}`}
            rx={3}
            ry={3}
            fill="var(--background)"
            stroke={LIT}
            strokeWidth={1.4}
            initial={playing ? { opacity: 0 } : false}
            animate={{ opacity: 1 }}
            transition={{ delay: 1.2, duration: 0.2 }}
          />
        </g>
      </At>
    </Iso>
  );
}

// ---------- two accounts: two folders, each with its own sessions ----------

const FOLDERS = [
  { x: 0, name: "work" },
  { x: 6.2, name: "personal" },
];

export function Accounts({ run }: Props) {
  const playing = run > 0;
  return (
    <Iso viewBox={VIEW} label="Two folders, work and personal, each with its own environment.">
      <At x={-42} y={8}>
        {FOLDERS.map((f, i) => (
          <g key={f.name}>
            {/* Its floor. */}
            <polygon points={top(f.x - 0.5, -1, f.x + 5.3, 1.9, 0)} stroke={LINE} strokeDasharray="3 3" fill="none" />
            {/* The sheet inside, lifting out on a play. */}
            <motion.g
              key={`${run}-${f.name}`}
              initial={playing ? { x: 0, y: 0 } : false}
              animate={playing ? { x: [0, 0, 0], y: [0, -12, 0] } : { x: 0, y: 0 }}
              transition={{ duration: 0.9, times: [0, 0.4, 1], ease: "easeInOut", delay: 0.2 + i * 0.25 }}
            >
              <Box from={[f.x + 0.5, 0.1, 1.7]} to={[f.x + 4.3, 0.3, 3.1]} />
              <g stroke={LINE} strokeLinecap="round">
                <polyline points={poly([f.x + 0.9, 0.3, 2.8], [f.x + 3.4, 0.3, 2.8])} />
              </g>
            </motion.g>
            {/* The folder, standing: its tab, then the body. */}
            <Box from={[f.x, 0, 2.6]} to={[f.x + 1.8, 0.45, 2.95]} />
            <Box from={[f.x, 0, 0]} to={[f.x + 4.8, 0.45, 2.6]} />
            <Txt at={onFront(f.x + 0.45, 0.45, 0.8)} tone="chalk" size={7}>
              {f.name}
            </Txt>
          </g>
        ))}
      </At>
    </Iso>
  );
}

// ---------- close the window: it goes, the agents keep working ----------

const AGENTS = [0.9, 3.6, 6.3];

export function Closed({ run, live = true }: Props) {
  const playing = run > 0;
  return (
    <Iso viewBox={VIEW} label="kennel's window closed, its agents still working under it, and the tray says when one needs you.">
      <At x={-40} y={-4}>
        {/* The window, closed: only its outline is left. */}
        <Box from={[0, 0, 2.3]} to={[8.8, 5.4, 2.7]} dashed />
        <motion.g
          key={`win-${run}`}
          initial={playing ? { opacity: 1 } : false}
          animate={{ opacity: 0 }}
          transition={{ delay: 0.35, duration: 0.5 }}
        >
          <Box from={[0, 0, 2.3]} to={[8.8, 5.4, 2.7]} />
        </motion.g>

        {/* The agents, still at work. */}
        {AGENTS.map((x, i) => (
          <g key={x}>
            <Box from={[x, 1.9, 0]} to={[x + 1.8, 3.7, 0.9]} />
            <g transform={onTop(x + 0.9, 2.8, 0.9)}>
              {i === 2 ? (
                <g stroke={LIT} fill="none" strokeWidth={1.3}>
                  <circle r={4} />
                  <circle r={1.6} fill={LIT} stroke="none" />
                </g>
              ) : (
                <path d="M 0 -4 A 4 4 0 1 1 -4 0" stroke={LIT} strokeWidth={1.3} strokeLinecap="round" fill="none">
                  {live && <animateTransform attributeName="transform" type="rotate" from="0" to="360" dur="1.2s" repeatCount="indefinite" />}
                </path>
              )}
            </g>
          </g>
        ))}

        {/* The tray, in front: kennel's icon, and a dot for the one that
            needs you. */}
        <Box from={[2.8, 6.6, 0]} to={[10.4, 7.9, 0.35]} />
        <polygon points={top(8.4, 6.85, 9.6, 7.65, 0.35)} stroke={LINE} fill={DIM} />
        <g transform={onTop(9.55, 6.9, 0.35)}>
          <motion.circle
            key={`dot-${run}`}
            r={2.4}
            fill={LIT}
            initial={playing ? { scale: 0 } : false}
            animate={{ scale: 1 }}
            transition={{ type: "spring", bounce: 0.5, duration: 0.5, delay: 1.0 }}
          />
          {playing && (
            <motion.circle
              key={`ping-${run}`}
              r={2.4}
              fill="none"
              stroke={LIT}
              initial={{ scale: 1, opacity: 0.9 }}
              animate={{ scale: 4, opacity: 0 }}
              transition={{ delay: 1.15, duration: 0.9, ease: "easeOut" }}
            />
          )}
        </g>
      </At>
    </Iso>
  );
}

// ---------- a terminal that knows code: a path opens the editor there ----------

export function Code({ run }: Props) {
  const playing = run > 0;
  const T = 0.4;
  const E = { x0: 7.6, x1: 13, y0: -4.6, y1: -0.6, z: 1.6 };
  const ET = E.z + 0.4;
  return (
    <Iso viewBox={VIEW} label="In the terminal, src/main.rs:42 is a link; clicked, the editor opens at line 42.">
      <At x={-62} y={-4}>
        {/* The editor, behind and up, with its lines numbered. */}
        <g stroke={LINE} strokeDasharray="3 3" strokeOpacity={0.8}>
          <polyline points={poly([E.x1, E.y1, E.z], [E.x1, E.y1, 0])} />
          <polyline points={poly([E.x0, E.y1, E.z], [E.x0, E.y1, 0])} />
        </g>
        <Box from={[E.x0, E.y0, E.z]} to={[E.x1, E.y1, ET]} />
        {[41, 42, 43].map((n, j) => {
          const y = E.y0 + 1.25 + j * 1.05;
          const hit = n === 42;
          return (
            <g key={n}>
              {hit && (
                <motion.polygon
                  key={`hl-${run}`}
                  points={top(E.x0 + 0.3, y - 0.75, E.x1 - 0.3, y + 0.25, ET)}
                  fill={DIM}
                  stroke={LIT}
                  initial={playing ? { opacity: 0 } : false}
                  animate={{ opacity: 1 }}
                  transition={{ delay: 1.0, duration: 0.25 }}
                />
              )}
              <Txt at={onTop(E.x0 + 0.5, y, ET)} tone={hit ? "chalk" : "smoke"} size={6}>
                {n}
              </Txt>
              <polyline
                points={poly([E.x0 + 2, y - 0.25, ET], [E.x0 + 2 + (hit ? 3.4 : j ? 2.4 : 3.8), y - 0.25, ET])}
                stroke={hit ? LIT : LINE}
                strokeLinecap="round"
              />
            </g>
          );
        })}

        {/* The terminal, and the agent's answer with the path in it. */}
        <Box from={[0, 0, 0]} to={[7.6, 5.4, T]} />
        <Txt at={onTop(0.6, 1.5, T)} size={6}>
          decoded twice, in
        </Txt>
        <g transform={onTop(0.6, 2.7, T)}>
          <text className="fill-chalk font-mono" fontSize={6.5} stroke="none">
            src/main.rs:42
          </text>
          <line x1={0} x2={55} y1={2} y2={2} stroke={LIT} strokeWidth={0.8} />
        </g>
        <Txt at={onTop(0.6, 3.9, T)} size={6} tone="smoke">
          fixed it, added a test
        </Txt>

        {/* The jump. */}
        <motion.path
          key={`jump-${run}`}
          d={`M ${p(4.6, 2.6, T)} C ${p(6.6, 2.4, T + 2.2)} ${p(8.4, -1.2, ET + 1.6)} ${p(9.4, -2.0, ET)}`}
          stroke={LIT}
          strokeDasharray="3 3"
          strokeLinecap="round"
          initial={playing ? { pathLength: 0, opacity: 1 } : false}
          animate={{ pathLength: 1, opacity: 1 }}
          transition={{ duration: 0.7, ease, delay: 0.3 }}
        />
      </At>
    </Iso>
  );
}

// ---------- 33 themes: a fan of swatch cards ----------

const SWATCHES = [
  { bg: "#18181b", fg: "#a1a1aa", dot: "#fafafa" },
  { bg: "#f4f4f5", fg: "#71717a", dot: "#18181b" },
  { bg: "#27272a", fg: "#71717a", dot: "#d4d4d8" },
  { bg: "#fafafa", fg: "#a1a1aa", dot: "#3f3f46" },
  { bg: "#09090b", fg: "#52525b", dot: "#e4e4e7" },
  { bg: "#e4e4e7", fg: "#52525b", dot: "#09090b" },
];
const CW = 4.2; // a card's width (y) and height (z)
const CH = 3.2;
const STEP = 1.55;

export function Themes({ run }: Props) {
  const playing = run > 0;
  return (
    <Iso viewBox={VIEW} label="A fan of theme cards, light and dark.">
      <At x={-34} y={20}>
        {SWATCHES.map((c, k) => {
          const x = k * STEP;
          const back = shift((SWATCHES.length - 1 - k) * STEP, 0, 0);
          return (
            <motion.g
              key={`${run}-${k}`}
              initial={playing ? { x: back.x, y: back.y } : false}
              animate={{ x: 0, y: 0 }}
              transition={{ type: "spring", bounce: 0.2, duration: 0.7, delay: 0.15 + (SWATCHES.length - 1 - k) * 0.06 }}
            >
              {/* A card standing on its edge: its top, then the face it
                  shows, in the theme's own colors. */}
              <g stroke={LINE} strokeLinejoin="round">
                <polygon fill={FACES[0]} points={poly([x, 0, CH], [x + 0.2, 0, CH], [x + 0.2, CW, CH], [x, CW, CH])} />
                <polygon fill={FACES[2]} points={poly([x, CW, CH], [x + 0.2, CW, CH], [x + 0.2, CW, 0], [x, CW, 0])} />
              </g>
              <g transform={onSide(x + 0.2, CW, CH)}>
                <rect width={CW * S} height={CH * S} fill={c.bg} stroke={LINE} />
                <rect x={4} y={4} width={12} height={CH * S - 8} rx={1} fill={c.fg} opacity={0.35} />
                <g stroke={c.fg} strokeLinecap="round" strokeWidth={1.4}>
                  <line x1={21} x2={50} y1={10} y2={10} />
                  <line x1={21} x2={42} y1={17} y2={17} />
                  <line x1={21} x2={46} y1={24} y2={24} />
                </g>
                <circle cx={23} cy={34} r={2.2} fill={c.dot} />
              </g>
            </motion.g>
          );
        })}
      </At>
    </Iso>
  );
}
