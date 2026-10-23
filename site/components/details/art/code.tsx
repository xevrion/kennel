"use client";

import { motion } from "motion/react";
import { onTop, p, poly } from "@/components/ui/iso";
import { APP, Slab, useBeats } from "./queue";

// A terminal that knows code: the agent's reply in a terminal slab, with
// src/main.rs:42 underlined. A click on it, and a link arcs over to the
// editor slab behind, which opens at line 42 and lights it.

const TERM = { x0: 0, x1: 13, y0: 4.2, y1: 10, z0: 0, z1: 0.4 };
const EDIT = { x0: 6, x1: 16, y0: -3.6, y1: 2.4, z0: 1.4, z1: 1.8 };
// The path's middle on the terminal, and line 42 in the editor.
const FROM: [number, number, number] = [3.4, 6.35, TERM.z1];
const TO: [number, number, number] = [7.7, -0.35, EDIT.z1];
const LINES = [
  { n: 40, len: 4.6 },
  { n: 41, len: 6.2 },
  { n: 42, len: 5.2 },
  { n: 43, len: 3.4 },
  { n: 44, len: 1.2 },
];

// Beats: reading, pointed at, clicked (the link arcs), opened at 42, rest.
const BEATS = [1600, 700, 700, 2600, 900] as const;

const pt = (x: number, y: number, z: number) => p(x, y, z).replace(",", " ");

export function CodeArt() {
  const { beat, setRef } = useBeats(BEATS, 3);
  const hovered = beat >= 1 && beat <= 3;
  const linked = beat === 2 || beat === 3;
  const opened = beat === 3;
  const arc = `M ${pt(...FROM)} C ${pt(FROM[0], FROM[1], 5.4)} ${pt(TO[0], TO[1] + 2, 5.6)} ${pt(...TO)}`;

  return (
    <svg
      ref={setRef}
      viewBox="-146 -30 410 218"
      className={`h-full w-auto max-w-full overflow-visible ${APP}`}
      fill="none"
      strokeWidth={1}
      aria-hidden
    >
      {/* The editor, behind and above. */}
      <Slab from={[EDIT.x0, EDIT.y0, EDIT.z0]} to={[EDIT.x1, EDIT.y1, EDIT.z1]} />
      <g transform={onTop(EDIT.x0 + 0.4, EDIT.y0 + 0.2, EDIT.z1)} stroke="none">
        <text x={0} y={10} className="font-mono" fontSize={7.5} fill="var(--k-muted)">
          main.rs
        </text>
      </g>
      {LINES.map(({ n, len }, i) => {
        const y = EDIT.y0 + 1.25 + i * 0.95;
        const lit = opened && n === 42;
        return (
          <g key={n}>
            {n === 42 && (
              <motion.polygon
                points={poly(
                  [EDIT.x0 + 0.2, y - 0.1, EDIT.z1],
                  [EDIT.x1 - 0.2, y - 0.1, EDIT.z1],
                  [EDIT.x1 - 0.2, y + 0.75, EDIT.z1],
                  [EDIT.x0 + 0.2, y + 0.75, EDIT.z1],
                )}
                fill="var(--k-accent)"
                initial={false}
                animate={{ opacity: lit ? 0.22 : 0 }}
                transition={{ duration: lit ? 0.3 : 0.6 }}
              />
            )}
            <g transform={onTop(EDIT.x0 + 0.4, y, EDIT.z1)} stroke="none">
              <text x={0} y={9.5} className="font-mono" fontSize={7.5} fill={lit ? "var(--k-fg)" : "var(--k-muted)"}>
                {n}
              </text>
            </g>
            <polyline
              points={poly([EDIT.x0 + 2, y + 0.33, EDIT.z1], [EDIT.x0 + 2 + len, y + 0.33, EDIT.z1])}
              stroke={lit ? "var(--k-fg)" : "var(--k-muted)"}
              strokeOpacity={lit ? 0.9 : 0.45}
              strokeWidth={2}
              strokeLinecap="round"
            />
          </g>
        );
      })}

      {/* The terminal, in front. */}
      <Slab from={[TERM.x0, TERM.y0, TERM.z0]} to={[TERM.x1, TERM.y1, TERM.z1]} />
      <g transform={onTop(TERM.x0 + 0.5, TERM.y0 + 0.4, TERM.z1)} stroke="none" className="font-mono">
        <circle cx={3} cy={8} r={2.6} fill="var(--k-ok)" />
        <text x={10} y={11} fontSize={8.5} fill="var(--k-fg)">
          The email is decoded twice, in
        </text>
        <text
          x={10}
          y={26}
          fontSize={8.5}
          fill={hovered ? "var(--k-accent)" : "var(--k-muted)"}
          style={{ transition: "fill 150ms" }}
        >
          src/main.rs:42
        </text>
        <line x1={10} x2={80} y1={30} y2={30} stroke={hovered ? "var(--k-accent)" : "var(--k-muted)"} strokeWidth={1} />
        <text x={10} y={45} fontSize={8.5} fill="var(--k-fg)">
          Fixed it, and added a test.
        </text>
        <text x={0} y={70} fontSize={8.5} fill="var(--k-muted)">
          &gt;
        </text>
      </g>

      {/* The pointer, gliding onto the path. */}
      <motion.g
        initial={false}
        animate={hovered ? { x: 0, y: 0, opacity: 1 } : { x: 18, y: 14, opacity: 0 }}
        transition={{ type: "spring", bounce: 0.1, duration: 0.5 }}
      >
        <g transform={`translate(${p(...FROM)}) translate(3 3) scale(${beat === 2 ? 0.7 : 0.8})`}>
          <path
            d="M0 0v12.2l3.1-2.9 2.1 4.6 2-.9-2.1-4.5H9L0 0Z"
            fill="var(--k-fg)"
            stroke="var(--k-bg)"
            strokeWidth={1}
            strokeLinejoin="round"
          />
        </g>
      </motion.g>

      {/* The link, arcing to the editor. */}
      <motion.path
        d={arc}
        stroke="var(--k-accent)"
        strokeWidth={1.5}
        pathLength={1}
        initial={false}
        animate={{ pathLength: linked ? 1 : 0, opacity: linked ? 1 : 0 }}
        transition={{ duration: linked ? 0.6 : 0.4, ease: "easeInOut" }}
        strokeLinecap="round"
      />
      <motion.circle
        cx={p(...TO).split(",")[0]}
        cy={p(...TO).split(",")[1]}
        r={2.5}
        fill="var(--k-accent)"
        initial={false}
        animate={{ opacity: opened ? 1 : 0 }}
      />
    </svg>
  );
}
