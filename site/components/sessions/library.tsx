"use client";

import { motion } from "motion/react";
import { useEffect, useState } from "react";
import { Box, Iso, LINE, onTop, poly } from "@/components/ui/iso";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";

// Every session on disk, laid out flat on the floor as tiles, grouped by
// project, with kennel's window floating behind them. A search sweeps the
// tiles, the one you meant stays lit, rises, and slides into the window's
// pane, where it resumes and gets a tab. The page's own alt+g
// (page-keys.tsx) plays it from the search. It loops only while on screen;
// with reduced motion it rests with the session open.

const S = 15;
// Screen offset of a move by (dx, dy, dz) in the drawing's units.
const shift = (dx: number, dy: number, dz: number) => ({
  x: (dx - dy) * 0.866 * S,
  y: (dx + dy) * 0.5 * S - dz * S,
});

// The tiles: four columns, three rows, in front of the window.
const COLS = 4;
const ROWS = 3;
const TW = 3;
const TD = 2.2;
const TH = 0.22;
const GX = 3.6;
const GY = 2.8;
const Y0 = 11;
const tile = (c: number, r: number) => ({ x: c * GX, y: Y0 + r * GY });
const PROJECTS = [
  { name: "api", from: 0, to: 1 },
  { name: "site", from: 2, to: 2 },
  { name: "infra", from: 3, to: 3 },
];
// Each tile's lines, so no two read alike.
const lens = (c: number, r: number) => [0, 1, 2].map((j) => 1 + (((c * 7 + r * 5 + j * 3) % 5) / 5) * 1.3);

// The one you're after: site, the middle row.
const PICK = { c: 2, r: 1 };
// The order the search sweeps them in: back to front, left to right.
const SWEEP = Array.from({ length: COLS * ROWS }, (_, i) => ({ c: i % COLS, r: Math.floor(i / COLS) }));
const STEP = 0.09;

// kennel's window, floating behind.
const WIN = { x0: 0, x1: 14, y0: 0, y1: 8.4, z: 4 };
const TOP = WIN.z + 0.6;
const SIDE = WIN.x0 + 3.4;
const TABS = 3;
// Where the picked tile lands: the middle of the pane.
const LAND = { x: 7.3, y: 3.4 };

// Beats: rest, search, rise, into the pane, resumed.
const BEATS = [900, SWEEP.length * STEP * 1000 + 500, 800, 900, 3000] as const;
const STILL = 4;

const LIT = "color-mix(in oklab, var(--foreground) 10%, transparent)";

export function Library({ className = "" }: { className?: string }) {
  const [ref, on] = useVisible<SVGSVGElement>();
  const reduce = usePrefersReducedMotion();
  const [beat, setBeat] = useState(0);
  const live = on && !reduce;

  useEffect(() => {
    if (!live) return;
    const t = setTimeout(() => setBeat((b) => (b + 1) % BEATS.length), BEATS[beat]);
    return () => clearTimeout(t);
  }, [beat, live]);

  // The page's alt+g plays it again from the search.
  useEffect(() => {
    const play = () => setBeat(1);
    window.addEventListener("kennel:sessions", play);
    return () => window.removeEventListener("kennel:sessions", play);
  }, []);

  const b = reduce ? STILL : beat;
  const searching = b === 1;
  const up = b >= 2;
  const home = b >= 3;
  const open = b >= 4;
  const from = tile(PICK.c, PICK.r);
  const move = shift(home ? LAND.x - from.x : 0, home ? LAND.y - from.y : 0, up ? TOP - TH + 0.05 : 0);
  const pickAt = SWEEP.findIndex((t) => t.c === PICK.c && t.r === PICK.r);

  return (
    <Iso
      svgRef={ref}
      viewBox="-275 -85 470 352"
      label="kennel's window floats behind every claude and codex session on the computer, laid out by project. A search finds one, and it rises into the window, where it resumes in a new tab."
      className={className}
    >
      {/* Where the window stands: its footprint and the drops to the floor. */}
      <g stroke={LINE} strokeDasharray="4 4" strokeOpacity={0.7}>
        <polygon points={poly([WIN.x0, WIN.y0, 0], [WIN.x1, WIN.y0, 0], [WIN.x1, WIN.y1, 0], [WIN.x0, WIN.y1, 0])} />
        <polyline points={poly([WIN.x0, WIN.y1, WIN.z], [WIN.x0, WIN.y1, 0])} />
        <polyline points={poly([WIN.x1, WIN.y1, WIN.z], [WIN.x1, WIN.y1, 0])} />
        <polyline points={poly([WIN.x1, WIN.y0, WIN.z], [WIN.x1, WIN.y0, 0])} />
      </g>

      {/* The window: a title strip, a sidebar of tabs, and the pane. */}
      <Box from={[WIN.x0, WIN.y0, WIN.z]} to={[WIN.x1, WIN.y1, TOP]} />
      <g stroke={LINE}>
        <polyline points={poly([WIN.x0 + 0.3, WIN.y0 + 1.2, TOP], [WIN.x1 - 0.3, WIN.y0 + 1.2, TOP])} />
        <polyline points={poly([SIDE, WIN.y0 + 1.2, TOP], [SIDE, WIN.y1 - 0.3, TOP])} />
      </g>
      <text transform={onTop(WIN.x0 + 0.5, WIN.y0 + 0.92, TOP)} className="fill-ash font-mono" fontSize={7.5} stroke="none">
        kennel
      </text>
      <text
        transform={onTop(SIDE + 0.5, WIN.y0 + 0.92, TOP)}
        className="fill-chalk font-mono"
        fontSize={7.5}
        stroke="none"
        style={{ opacity: open ? 1 : 0, transition: "opacity 400ms ease" }}
      >
        claude --resume 0f4f834e
      </text>
      {Array.from({ length: TABS + 1 }, (_, k) => {
        const y = WIN.y0 + 1.7 + k * 0.95;
        const fresh = k === TABS;
        return (
          <polygon
            key={k}
            points={poly([WIN.x0 + 0.5, y, TOP], [SIDE - 0.4, y, TOP], [SIDE - 0.4, y + 0.6, TOP], [WIN.x0 + 0.5, y + 0.6, TOP])}
            stroke={fresh ? "var(--foreground)" : LINE}
            strokeWidth={fresh ? 1.5 : 1}
            fill={fresh ? LIT : "none"}
            style={fresh ? { opacity: open ? 1 : 0, transition: "opacity 400ms ease" } : undefined}
          />
        );
      })}

      {/* Projects: a dashed outline around each one's sessions. */}
      <g stroke={LINE} strokeDasharray="4 4" strokeOpacity={0.7}>
        {PROJECTS.map((pj) => {
          const a = tile(pj.from, 0);
          const z = tile(pj.to, ROWS - 1);
          return (
            <polygon
              key={pj.name}
              points={poly(
                [a.x - 0.3, a.y - 0.3, 0],
                [z.x + TW + 0.3, a.y - 0.3, 0],
                [z.x + TW + 0.3, z.y + TD + 0.3, 0],
                [a.x - 0.3, z.y + TD + 0.3, 0],
              )}
            />
          );
        })}
      </g>
      {PROJECTS.map((pj) => {
        const a = tile(pj.from, ROWS - 1);
        return (
          <text key={pj.name} transform={onTop(a.x - 0.2, a.y + TD + 1.15, 0)} className="fill-ash font-mono" fontSize={9} stroke="none">
            {pj.name}
          </text>
        );
      })}

      {/* The sessions. The picked one stays in place until it rises. */}
      {SWEEP.map(({ c, r }, i) => {
        const t = tile(c, r);
        const picked = i === pickAt;
        if (picked && up) return <Box key={i} from={[t.x, t.y, 0]} to={[t.x + TW, t.y + TD, TH]} dashed />;
        const face = poly([t.x, t.y, TH], [t.x + TW, t.y, TH], [t.x + TW, t.y + TD, TH], [t.x, t.y + TD, TH]);
        return (
          <g key={i}>
            <Box from={[t.x, t.y, 0]} to={[t.x + TW, t.y + TD, TH]} />
            <TileLines x={t.x} y={t.y} c={c} r={r} />
            {/* The search passes over every tile; the match stays lit. */}
            <motion.polygon
              points={face}
              stroke="var(--foreground)"
              strokeWidth={1.5}
              fill={LIT}
              initial={false}
              animate={
                picked
                  ? { opacity: b >= 1 ? 1 : 0 }
                  : { opacity: searching ? [0, 1, 0] : 0 }
              }
              transition={
                searching
                  ? { type: "tween", duration: picked ? 0.2 : 0.35, delay: i * STEP, ease: "easeOut" }
                  : { duration: 0.2 }
              }
            />
          </g>
        );
      })}

      {/* The picked session, once it leaves the floor. */}
      <motion.g
        initial={false}
        animate={{ ...move, opacity: up ? 1 : 0 }}
        transition={up ? { type: "spring", bounce: 0.15, duration: 0.75, opacity: { duration: 0 } } : { duration: 0 }}
      >
        <Box from={[from.x, from.y, 0]} to={[from.x + TW, from.y + TD, TH]} />
        <polygon
          points={poly([from.x, from.y, TH], [from.x + TW, from.y, TH], [from.x + TW, from.y + TD, TH], [from.x, from.y + TD, TH])}
          stroke="var(--foreground)"
          strokeWidth={1.5}
          fill="color-mix(in oklab, var(--foreground) 10%, var(--background))"
        />
        <TileLines x={from.x} y={from.y} c={PICK.c} r={PICK.r} bright />
      </motion.g>
    </Iso>
  );
}

function TileLines({ x, y, c, r, bright = false }: { x: number; y: number; c: number; r: number; bright?: boolean }) {
  return (
    <g stroke={bright ? "var(--foreground)" : LINE} strokeLinecap="round" strokeWidth={bright ? 1.5 : 1}>
      {lens(c, r).map((len, j) => (
        <polyline key={j} points={poly([x + 0.4, y + 0.55 + j * 0.55, TH], [x + 0.4 + len, y + 0.55 + j * 0.55, TH])} />
      ))}
    </g>
  );
}
