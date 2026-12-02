"use client";

import { animate, motion, useMotionValue, useTransform, type Easing, type MotionValue } from "motion/react";
import { useEffect } from "react";
import { onTop, poly } from "@/components/ui/iso";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";
import { APP } from "./queue";

// Plan limits in view: kennel's limits panel as a slab in its own colours
// (the kennel theme on a dark page, kennel light on a light one), two
// meters of cells on it. Claude's five hours stand at 42%,
// Codex's week at 18%; the lit cells rise out of the slab in grey, as a bar
// with room is in the app,
// one after another, hold, and settle again. It runs only while on screen;
// with reduced motion the meters rest full.

// kennel's palettes (APP), with the meters' own wells: a step up from the
// slab in the dark, a step down from it in the light. The lit block's sides
// are its grey in shade.
const K = {
  bg: "var(--k-bg)",
  side: "var(--k-side)",
  fg: "var(--k-fg)",
  muted: "var(--k-muted)",
  // A limit's bar is grey until 80% used, as the app's are: amber is for
  // a window running short.
  accent: "var(--k-muted)",
  accentSide: "color-mix(in oklab, var(--k-muted) 80%, black)",
  accentFront: "color-mix(in oklab, var(--k-muted) 66%, black)",
  cell: "var(--k-cell)",
  cellSide: "var(--k-cell-side)",
  edge: "var(--k-edge)",
};
const CELL_VARS = "[--k-cell:#dde0e6] [--k-cell-side:#c6c9d2] dark:[--k-cell:#262628] dark:[--k-cell-side:#1a1a1b]";

const W = 14.6; // the slab, along x
const D = 8.1; // and along y
const H = 0.5;
const CELLS = 20;
const CW = 0.5; // a cell's width
const PITCH = 0.62;
const CD = 0.85; // a cell's depth
const X0 = 1.15;
const REST = 0.1; // an unlit cell stands this far out of the slab
const RISE = 0.58; // a lit one this much more
const ROWS = [
  { y: 2.6, fill: 8.4, label: "Claude", detail: "5h 42%", note: "resets in 2h 10m" },
  { y: 5.75, fill: 3.6, label: "Codex", detail: "Week 18%", note: "" },
];

const clamp = (n: number) => Math.min(1, Math.max(0, n));

export function LimitsArt() {
  const [ref, on] = useVisible<SVGSVGElement>();
  const reduce = usePrefersReducedMotion();
  const fills = [useMotionValue(reduce ? ROWS[0].fill : 0), useMotionValue(reduce ? ROWS[1].fill : 0)];
  const [a, b] = fills;

  // The meters fill, hold, and empty again, the second a beat behind.
  useEffect(() => {
    if (reduce) {
      a.set(ROWS[0].fill);
      b.set(ROWS[1].fill);
      return;
    }
    if (!on) return;
    const loop = { duration: 7, times: [0, 0.28, 0.86, 1], repeat: Infinity, ease: ["easeOut", "linear", "easeIn"] as Easing[] };
    const one = animate(a, [0, ROWS[0].fill, ROWS[0].fill, 0], loop);
    const two = animate(b, [0, ROWS[1].fill, ROWS[1].fill, 0], { ...loop, delay: 0.35 });
    return () => {
      one.stop();
      two.stop();
    };
  }, [on, reduce, a, b]);

  return (
    <svg
      ref={ref}
      viewBox="-110 -16 304 196"
      className={`h-full w-auto max-w-full overflow-visible ${APP} ${CELL_VARS}`}
      fill="none"
      strokeWidth={1}
      strokeLinejoin="round"
    >
      {/* The panel: a slab in kennel's own colours. */}
      <polygon points={poly([W, 0, H], [W, D, H], [W, D, 0], [W, 0, 0])} fill={"var(--k-deep)"} stroke={K.edge} />
      <polygon points={poly([0, D, H], [W, D, H], [W, D, 0], [0, D, 0])} fill={K.side} stroke={K.edge} />
      <polygon points={poly([0, 0, H], [W, 0, H], [W, D, H], [0, D, H])} fill={K.bg} stroke={K.edge} />

      {/* Its title, and the key that opens it. */}
      <text transform={onTop(X0, 1.1, H)} className="font-mono" fontSize={7} fill={K.muted} stroke="none">
        plan limits
      </text>
      <Keycap x={W - 2.55} w={1.25} label="Alt" />
      <Keycap x={W - 1.15} w={0.7} label="L" />

      {ROWS.map((r, k) => (
        <g key={r.label}>
          {Array.from({ length: CELLS }, (_, i) => (
            <Cell key={i} i={i} x={X0 + i * PITCH} y={r.y} fill={fills[k]} />
          ))}
          <text transform={onTop(X0, r.y + CD + 0.95, H)} className="font-mono" fontSize={7.4} stroke="none">
            <tspan fill={K.fg}>{r.label}</tspan>
            <tspan fill={K.muted}> {r.detail}</tspan>
          </text>
          {r.note && (
            <text
              transform={onTop(X0 + (CELLS - 1) * PITCH + CW, r.y + CD + 0.95, H)}
              className="font-mono"
              fontSize={7.4}
              fill={K.muted}
              stroke="none"
              textAnchor="end"
            >
              {r.note}
            </text>
          )}
        </g>
      ))}
    </svg>
  );
}

function Keycap({ x, w, label }: { x: number; w: number; label: string }) {
  const [y0, y1, z] = [0.35, 1.1, H + 0.22];
  return (
    <g>
      <polygon points={poly([x + w, y0, z], [x + w, y1, z], [x + w, y1, H], [x + w, y0, H])} fill={K.cellSide} stroke={K.edge} />
      <polygon points={poly([x, y1, z], [x + w, y1, z], [x + w, y1, H], [x, y1, H])} fill={K.cellSide} stroke={K.edge} />
      <polygon points={poly([x, y0, z], [x + w, y0, z], [x + w, y1, z], [x, y1, z])} fill={K.cell} stroke={K.edge} />
      <text
        transform={onTop(x + w / 2, y0 + 0.62, z)}
        className="font-mono"
        fontSize={5.2}
        fill={K.muted}
        stroke="none"
        textAnchor="middle"
      >
        {label}
      </text>
    </g>
  );
}

// One cell: its dark well in the slab, and the lit block that rises from it
// as the meter passes. A part-filled cell rises part way, fainter.
function Cell({ i, x, y, fill }: { i: number; x: number; y: number; fill: MotionValue<number> }) {
  const lit = useTransform(fill, (f) => clamp(f - i));
  const z = useTransform(lit, (l) => H + REST + l * RISE);
  const top = useTransform(z, (t) => poly([x, y, t], [x + CW, y, t], [x + CW, y + CD, t], [x, y + CD, t]));
  const right = useTransform(z, (t) => poly([x + CW, y, t], [x + CW, y + CD, t], [x + CW, y + CD, H], [x + CW, y, H]));
  const front = useTransform(z, (t) => poly([x, y + CD, t], [x + CW, y + CD, t], [x + CW, y + CD, H], [x, y + CD, H]));
  const glow = useTransform(lit, (l) => Math.sqrt(l));
  const t0 = H + REST;
  return (
    <g>
      {/* The well: an unlit cell. */}
      <polygon points={poly([x + CW, y, t0], [x + CW, y + CD, t0], [x + CW, y + CD, H], [x + CW, y, H])} fill={K.cellSide} />
      <polygon points={poly([x, y + CD, t0], [x + CW, y + CD, t0], [x + CW, y + CD, H], [x, y + CD, H])} fill={K.cellSide} />
      <polygon points={poly([x, y, t0], [x + CW, y, t0], [x + CW, y + CD, t0], [x, y + CD, t0])} fill={K.cell} stroke={K.edge} />
      {/* The lit block, grey as a bar with room is. */}
      <motion.g style={{ opacity: glow }}>
        <motion.polygon points={right} fill={K.accentSide} />
        <motion.polygon points={front} fill={K.accentFront} />
        <motion.polygon points={top} fill={K.accent} />
      </motion.g>
    </g>
  );
}
