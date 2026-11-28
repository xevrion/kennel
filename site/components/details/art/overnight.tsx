"use client";

import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import { onFront, onTop, poly } from "@/components/ui/iso";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";
import { APP } from "./queue";

// Keeps going overnight: a tab at night, as a slab in kennel's own colours
// (APP: the kennel theme on a dark page, kennel light on a light one) under
// the moon, its limit reached until 02:00. A clock stands on it; when it
// turns 02:00, "continue" types itself and the tab goes back to work. It
// plays while on screen; with reduced motion it rests at the end, working.

const K = {
  bg: "var(--k-bg)",
  side: "var(--k-side)",
  fg: "var(--k-fg)",
  muted: "var(--k-muted)",
  accent: "var(--k-accent)",
  edge: "var(--k-edge)",
  key: "var(--k-key)",
};
const KEY_VARS = "[--k-key:#dde0e6] dark:[--k-key:#262628]";

const W = 13.6;
const D = 8.0;
const H = 0.5;
const X0 = 0.9;
const WORD = "continue";
const FONT = 8.2;
// The clock: a block standing at the back of the slab.
const C = { x0: 9.4, x1: 12.9, y0: 0.35, y1: 1.05, z: H + 2.3 };

// Beats: before 02:00, 02:00, typing, working, hold.
const BEATS = [1500, 500, WORD.length * 95 + 350, 4200];

export function OvernightArt() {
  const [ref, on] = useVisible<SVGSVGElement>();
  const reduce = usePrefersReducedMotion();
  const [beat, setBeat] = useState(0);
  const [typed, setTyped] = useState(0);
  const live = on && !reduce;

  useEffect(() => {
    if (live) ref.current?.unpauseAnimations();
    else ref.current?.pauseAnimations();
  }, [live, ref]);

  useEffect(() => {
    if (!live) return;
    const t = setTimeout(() => {
      setBeat((b) => (b + 1) % BEATS.length);
      if (beat === BEATS.length - 1) setTyped(0);
    }, BEATS[beat]);
    return () => clearTimeout(t);
  }, [beat, live]);

  // "continue", a letter at a time, once it's 02:00.
  useEffect(() => {
    if (!live || beat !== 2 || typed >= WORD.length) return;
    const t = setTimeout(() => setTyped((n) => n + 1), 95);
    return () => clearTimeout(t);
  }, [beat, typed, live]);

  const b = reduce ? 3 : beat;
  // Once it's working the word is always whole, even if a slow frame
  // left the typing behind.
  const n = reduce || b >= 3 ? WORD.length : b === 2 ? typed : 0;
  const time = b >= 1 ? "02:00" : "01:59";
  const working = b >= 3;
  // Where the caret sits: after the prompt and what's typed so far.
  const caretX = 2 * FONT * 0.6 + n * FONT * 0.6;

  return (
    <svg
      ref={ref}
      viewBox="-110 -66 296 236"
      className={`h-full w-auto max-w-full overflow-visible ${APP} ${KEY_VARS}`}
      fill="none"
      strokeWidth={1}
      strokeLinejoin="round"
    >
      {/* The night: a moon and a few stars. */}
      <path
        d="M -86 -58 a 15 15 0 1 0 19 19 a 11.5 11.5 0 1 1 -19 -19 z"
        fill="#f6f1e4"
        stroke="color-mix(in oklab, var(--foreground) 22%, transparent)"
      />
      {[
        [-40, -48, 1.3],
        [-20, -30, 0.9],
        [-58, -18, 1],
        [12, -54, 1.1],
      ].map(([cx, cy, r]) => (
        <circle key={`${cx}`} cx={cx} cy={cy} r={r} fill={K.muted} opacity={0.8} />
      ))}

      {/* The tab: a slab in kennel's own colours. */}
      <polygon points={poly([W, 0, H], [W, D, H], [W, D, 0], [W, 0, 0])} fill={"var(--k-deep)"} stroke={K.edge} />
      <polygon points={poly([0, D, H], [W, D, H], [W, D, 0], [0, D, 0])} fill={K.side} stroke={K.edge} />
      <polygon points={poly([0, 0, H], [W, 0, H], [W, D, H], [0, D, H])} fill={K.bg} stroke={K.edge} />
      <polyline points={poly([0.3, 1.6, H], [W - 0.3, 1.6, H])} stroke={K.edge} />
      <text transform={onTop(X0, 1.15, H)} className="font-mono" fontSize={6.6} fill={K.muted} stroke="none">
        rate limiter
      </text>

      {/* The clock, standing on it. */}
      <polygon
        points={poly([C.x1, C.y0, C.z], [C.x1, C.y1, C.z], [C.x1, C.y1, H], [C.x1, C.y0, H])}
        fill={K.side}
        stroke={K.edge}
      />
      <polygon
        points={poly([C.x0, C.y0, C.z], [C.x1, C.y0, C.z], [C.x1, C.y1, C.z], [C.x0, C.y1, C.z])}
        fill={K.key}
        stroke={K.edge}
      />
      <polygon
        points={poly([C.x0, C.y1, C.z], [C.x1, C.y1, C.z], [C.x1, C.y1, H], [C.x0, C.y1, H])}
        fill={K.bg}
        stroke={K.edge}
      />
      <g transform={onFront(C.x0, C.y1, C.z)}>
        <AnimatePresence initial={false} mode="popLayout">
          <motion.text
            key={time}
            x={((C.x1 - C.x0) * 15) / 2}
            y={0}
            textAnchor="middle"
            className="font-mono"
            fontSize={13}
            fontWeight={600}
            fill={b >= 1 ? K.accent : K.muted}
            stroke="none"
            initial={{ opacity: 0, y: 17 }}
            animate={{ opacity: 1, y: 23 }}
            exit={{ opacity: 0, y: 29 }}
            transition={{ type: "spring", bounce: 0.3, duration: 0.45 }}
          >
            {time}
          </motion.text>
        </AnimatePresence>
      </g>

      {/* What the tab says. */}
      <text transform={onTop(X0, 3.25, H)} className="font-mono" fontSize={FONT} fill={K.muted} stroke="none">
        usage limit reached · resets 02:00
      </text>
      <g transform={onTop(X0, 4.95, H)}>
        <text className="font-mono" fontSize={FONT} stroke="none">
          <tspan fill={K.muted}>&gt; </tspan>
          <tspan fill={K.fg}>{WORD.slice(0, n)}</tspan>
        </text>
        {!working && (
          <rect x={caretX} y={-FONT * 0.8} width={FONT * 0.6} height={FONT} fill={K.fg} opacity={0.75}>
            <animate attributeName="opacity" values="0.75;0;0.75" dur="1s" repeatCount="indefinite" calcMode="discrete" />
          </rect>
        )}
      </g>
      <g transform={onTop(X0, 6.65, H)}>
        <motion.g initial={false} animate={{ opacity: working ? 1 : 0 }} transition={{ duration: 0.3 }}>
          <g transform={`translate(${FONT * 0.42} ${-FONT * 0.32})`}>
            <path d="M 0 -3.4 A 3.4 3.4 0 1 1 -3.4 0" stroke={K.accent} strokeWidth={1.4} strokeLinecap="round">
              <animateTransform attributeName="transform" type="rotate" from="0" to="360" dur="1s" repeatCount="indefinite" />
            </path>
          </g>
          <text x={FONT * 1.5} className="font-mono" fontSize={FONT} stroke="none">
            <tspan fill={K.fg}>working</tspan>
            <tspan fill={K.muted}> · 02:00</tspan>
          </text>
        </motion.g>
      </g>
    </svg>
  );
}
