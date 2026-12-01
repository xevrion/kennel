"use client";

import { motion } from "motion/react";
import { onTop, poly } from "@/components/ui/iso";
import { APP, S, Slab, useBeats } from "./queue";

// Your tabs in your status bar: a terminal lying flat, in kennel's own
// colours, where `kennel-desktop waiting` lists the tabs waiting on you
// (in the words it prints) and the README's `--json | jq length` counts
// them; then the count lifts onto a bar of its own above the terminal, as
// a status bar or a prompt would show it. With reduced motion it rests with
// every line shown.

const W = 15.4;
const D = 9.2;
const TOP = 0.45;
const BAR = { x0: 7.4, x1: W - 0.5, y0: 0.5, y1: 1.7 };
const BAR_Z = TOP + 1.4;

const LINES = [
  { text: "$ kennel-desktop waiting", at: 1, prompt: true },
  { text: "api (claude) for 4 minutes: Run git push", at: 2 },
  { text: "web (codex) for 1 minute: waits on you", at: 2 },
  { text: "$ kennel-desktop waiting --json | jq length", at: 3, prompt: true },
  { text: "2", at: 4 },
] as const;

// Beats: an empty prompt, the command, its list, the count's command, the
// count and the bar.
const BEATS = [900, 1100, 1800, 1100, 2800] as const;
// The line the cursor waits on at each beat.
const CURSOR = [0, 1, 3, 4, 5];

export function ScriptsArt() {
  const { beat, setRef } = useBeats(BEATS, 4);

  return (
    <svg
      ref={setRef}
      viewBox="-128 -40 316 232"
      className={`h-full w-auto max-w-full overflow-visible ${APP}`}
      fill="none"
      strokeWidth={1}
      aria-hidden
    >
      <Slab from={[0, 0, 0]} to={[W, D, TOP]} />
      <polygon
        points={poly([0.5, 2.3, TOP], [W - 0.5, 2.3, TOP], [W - 0.5, D - 0.5, TOP], [0.5, D - 0.5, TOP])}
        fill="var(--k-side)"
        stroke="var(--k-edge)"
        strokeLinejoin="round"
      />

      {/* The terminal's lines, each in on its beat. */}
      <g transform={onTop(0.9, 2.45, TOP)} stroke="none" className="font-mono">
        {LINES.map((l, i) => (
          <motion.text
            key={i}
            x={0}
            y={12 + i * 13.5}
            fontSize={7.2}
            fill={"prompt" in l ? "var(--k-fg)" : "var(--k-muted)"}
            initial={false}
            animate={{ opacity: beat >= l.at ? 1 : 0 }}
            transition={{ duration: 0.25 }}
          >
            {l.text}
          </motion.text>
        ))}
        {/* The cursor, on the line it's typing next. */}
        <rect
          x={0}
          y={4 + CURSOR[beat] * 13.5}
          width={4.5}
          height={9}
          fill="var(--k-fg)"
          opacity={0.75}
        >
          <animate attributeName="opacity" values="0.75;0;0.75" dur="1.1s" repeatCount="indefinite" />
        </rect>
      </g>

      {/* The bar the count goes to. */}
      <motion.path
        d={[
          [BAR.x0, BAR.y1],
          [BAR.x1, BAR.y1],
          [BAR.x1, BAR.y0],
        ]
          .map(([x, y]) => `M ${poly([x, y, BAR_Z])} L ${poly([x, y, TOP])}`)
          .join(" ")}
        stroke="var(--k-accent)"
        strokeDasharray="2 3"
        strokeOpacity={0.7}
        initial={false}
        animate={{ opacity: beat >= 4 ? 1 : 0 }}
        transition={{ duration: 0.3 }}
      />
      <motion.g
        initial={false}
        animate={{ opacity: beat >= 4 ? 1 : 0, y: beat >= 4 ? 0 : S * 0.6 }}
        transition={{ type: "spring", bounce: 0.2, duration: 0.6 }}
      >
        <Slab from={[BAR.x0, BAR.y0, BAR_Z]} to={[BAR.x1, BAR.y1, BAR_Z + 0.18]} edge="var(--k-accent)" />
        <g transform={onTop(BAR.x0 + 0.35, BAR.y0, BAR_Z + 0.18)} stroke="none" className="font-mono">
          <circle cx={5} cy={9} r={2.6} fill="var(--k-warn)" />
          <text x={12} y={11.8} fontSize={7.5} fill="var(--k-fg)">
            2 waiting
          </text>
        </g>
      </motion.g>
    </svg>
  );
}
