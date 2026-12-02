"use client";

import { animate, motion, useMotionValue, useTransform } from "motion/react";
import { useEffect } from "react";
import { onTop, poly } from "@/components/ui/iso";
import { APP, S, Slab, Spinner, useBeats } from "./queue";

// Continue in…: kennel's window lying flat, a claude tab stopped at its
// limit, and under it a new codex tab, still a dashed slot. The session's
// task lifts out written, waits over the slot for you to read it, drops in,
// and the codex tab works on it while the claude tab holds back. In
// kennel's own colours; with reduced motion the task waits over the slot.

const W = 14.6;
const D = 9.6;
const TOP = 0.45;
const ROW_A = { y0: 1.45, y1: 3.65 };
const ROW_B = { y0: 6.85, y1: 9.05 };
const SLOT = { x0: 0.5, x1: W - 0.5 };
const CARD = { x0: 1.2, x1: W - 1.2, y0: 6.95, y1: 8.95 };
const CARD_T = 0.18;
const HOVER = 1.7;

// Beats: stopped at its limit, the task lifts out, waits to be read, drops
// in, the codex tab works.
const BEATS = [1500, 700, 2600, 700, 2600] as const;

export function ContinueArt() {
  const { beat, reduce, setRef } = useBeats(BEATS, 2);
  const z = useMotionValue(HOVER);
  const lift = useTransform(z, (v) => -v * S);
  const drops = useTransform(z, (v) =>
    [
      [CARD.x0, CARD.y1],
      [CARD.x1, CARD.y1],
      [CARD.x1, CARD.y0],
    ]
      .map(([x, y]) => `M ${poly([x, y, TOP + v])} L ${poly([x, y, TOP])}`)
      .join(" "),
  );
  const dropOn = useTransform(z, [0.15, 0.6], [0, 1]);

  useEffect(() => {
    if (reduce) {
      z.set(HOVER);
      return;
    }
    if (beat === 0) z.set(HOVER + 0.9);
    else if (beat === 1) animate(z, HOVER, { type: "spring", bounce: 0.25, duration: 0.7 });
    else if (beat === 3) animate(z, 0, { type: "spring", bounce: 0.15, duration: 0.6 });
  }, [beat, reduce, z]);

  const cardOn = beat >= 1 && beat <= 3 ? 1 : 0;
  const handed = beat === 4;

  return (
    <svg
      ref={setRef}
      viewBox="-132 -14 300 200"
      className={`h-full w-auto max-w-full overflow-visible ${APP}`}
      fill="none"
      strokeWidth={1}
      aria-hidden
    >
      <Slab from={[0, 0, 0]} to={[W, D, TOP]} />

      {/* The folder, and the key. */}
      <g transform={onTop(0.6, 0.45, TOP)} stroke="none">
        <path d="M0 2.5 V9 H10 V3.6 H5 L4 2.5 Z" stroke="var(--k-muted)" strokeWidth={1} strokeLinejoin="round" fill="none" />
        <text x={15} y={9} className="font-mono" fontSize={8} fill="var(--k-muted)">
          api
        </text>
      </g>
      <Key x={8.2} y={0.4} label="Alt" w={1.75} />
      <Key x={10.1} y={0.4} label="Shift" w={2.3} />
      <Key x={12.55} y={0.4} label="N" w={1.1} />

      {/* The claude tab, stopped at its limit. */}
      <polygon points={poly([0.4, ROW_A.y0, TOP], [W - 0.4, ROW_A.y0, TOP], [W - 0.4, ROW_A.y1, TOP], [0.4, ROW_A.y1, TOP])} fill="var(--k-row)" />
      <circle r={2.6} transform={onTop(1.3, ROW_A.y0 + 0.65, TOP)} fill="var(--k-warn)" />
      <g transform={onTop(2.1, ROW_A.y0, TOP)} stroke="none" className="font-mono">
        <text x={0} y={12} fontSize={8.5} fill="var(--k-fg)">
          fix login 500
          <tspan dx={6} fontSize={7} fill="var(--k-muted)">
            Claude
          </tspan>
        </text>
        {/* The tab's "Continue at" mark: armed until its task goes on in the
            codex tab, then only offered. Armed is the accent's color, the
            text's in Kennel's themes, where the accent is the waiting amber. */}
        <text x={0} y={24} fontSize={7} fill={handed ? "var(--k-muted)" : "var(--k-fg)"}>
          {handed ? "Continue at 2pm" : "Continues at 2pm"}
        </text>
      </g>

      {/* Where the codex tab will be: a dashed slot, then the tab at work. */}
      {handed ? (
        <>
          <polygon points={poly([0.4, ROW_B.y0, TOP], [W - 0.4, ROW_B.y0, TOP], [W - 0.4, ROW_B.y1, TOP], [0.4, ROW_B.y1, TOP])} fill="var(--k-row)" />
          <Spinner x={1.3} y={ROW_B.y0 + 0.65} z={TOP} r={3.4} />
          <g transform={onTop(2.1, ROW_B.y0, TOP)} stroke="none" className="font-mono">
            <text x={0} y={12} fontSize={8.5} fill="var(--k-fg)">
              fix login 500
              <tspan dx={6} fontSize={7} fill="var(--k-muted)">
                Codex
              </tspan>
            </text>
            <text x={0} y={24} fontSize={7} fill="var(--k-muted)">
              working · main ~/Coding/api
            </text>
          </g>
        </>
      ) : (
        <>
          <polygon
            points={poly([SLOT.x0, ROW_B.y0, TOP], [SLOT.x1, ROW_B.y0, TOP], [SLOT.x1, ROW_B.y1, TOP], [SLOT.x0, ROW_B.y1, TOP])}
            stroke="var(--k-muted)"
            strokeOpacity={0.55}
            strokeDasharray="3 3"
          />
          <g transform={onTop(1.0, ROW_B.y0 + 0.55, TOP)} stroke="none">
            <text x={0} y={12} className="font-mono" fontSize={7.5} fill="var(--k-muted)">
              New tab · Codex · ~/Coding/api
            </text>
          </g>
        </>
      )}

      {/* Where it will land. */}
      <motion.path d={drops} stroke="var(--k-accent)" strokeDasharray="2 3" style={{ opacity: dropOn }} strokeOpacity={0.7} />

      {/* The task, written for you to read and edit before it goes in. */}
      <motion.g style={{ y: lift }} animate={{ opacity: cardOn }} transition={{ duration: cardOn ? 0.45 : 0.35 }}>
        <Slab from={[CARD.x0, CARD.y0, TOP]} to={[CARD.x1, CARD.y1, TOP + CARD_T]} edge="var(--k-accent)" />
        <g transform={onTop(CARD.x0 + 0.4, CARD.y0, TOP + CARD_T)} stroke="none" className="font-mono">
          <text x={0} y={12} fontSize={7} fill="var(--k-muted)">
            task
            <tspan dx={4} fill="var(--k-fg)">
              fix the 500 on login
            </tspan>
          </text>
          <text x={0} y={24} fontSize={7} fill="var(--k-muted)">
            edited src/auth.rs · token ••••••
          </text>
        </g>
      </motion.g>
    </svg>
  );
}

// A keycap lying on the window's top.
function Key({ x, y, label, w }: { x: number; y: number; label: string; w: number }) {
  return (
    <g>
      <polygon
        points={poly([x, y, TOP], [x + w, y, TOP], [x + w, y + 0.85, TOP], [x, y + 0.85, TOP])}
        fill="var(--k-side)"
        stroke="var(--k-edge)"
        strokeLinejoin="round"
      />
      <g transform={onTop(x + 0.3, y, TOP)} stroke="none">
        <text x={0} y={9.6} className="font-mono" fontSize={7} fill="var(--k-muted)">
          {label}
        </text>
      </g>
    </g>
  );
}
