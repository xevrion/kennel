"use client";

import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import { Mark } from "@/components/agents/logos";
import { Box, FACES, Iso, LINE, onFront, onTop, p, poly } from "@/components/ui/iso";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";

// The kennel itself, a doghouse with its door open, and the agent CLIs
// queued up the path, hopping one slot nearer each beat until the front one
// goes in. Runs only while on screen; with reduced motion they wait in line.

const S = 15;
const AGENTS = ["claude", "codex", "gemini", "bash"];
const BEAT = 1500;

// The house: x across its front, y front to back, z up; the door on the
// front, under the gable.
const W = 7;
const D = 6;
const H = 4;
const RIDGE = H + 3;
const EAVE = 0.5;
const EAVE_Z = H - (EAVE * (RIDGE - H)) / (W / 2);
const FASCIA = 0.35;
const DOOR = { x0: 2.2, x1: 4.8, side: 1 };

// The queue: where each slot stands on the path, front first.
const BLOCK = 1.4;
const SLOT = 2.7;
const slotY = (k: number) => D + 1.5 + k * SLOT;
const SLOTS = 3;
const PLATE = { x0: -1.4, x1: W + 1.6, y0: -1.2, y1: D + 1.5 + 2 * SLOT + BLOCK + 1, h: 0.4 };
const shift = (dy: number, dz = 0) => ({ x: -dy * 0.866 * S, y: dy * 0.5 * S - dz * S });

// A round-topped outline in the front's plane, as (x, z) points.
function arch(x0: number, x1: number, side: number, n = 12) {
  const r = (x1 - x0) / 2;
  const pts: [number, number][] = [[x0, 0]];
  for (let i = 0; i <= n; i++) {
    const t = Math.PI - (i / n) * Math.PI;
    pts.push([x0 + r + r * Math.cos(t), side + r * Math.sin(t)]);
  }
  pts.push([x1, 0]);
  return pts;
}

export function Homecoming({ className = "" }: { className?: string }) {
  const [ref, on] = useVisible<SVGSVGElement>();
  const reduce = usePrefersReducedMotion();
  const [n, setN] = useState(0);
  const live = on && !reduce;

  useEffect(() => {
    if (!live) return;
    const t = setTimeout(() => setN((x) => x + 1), BEAT);
    return () => clearTimeout(t);
  }, [n, live]);

  const xc = W / 2;
  const cx0 = xc - BLOCK / 2;
  const queue = Array.from({ length: SLOTS }, (_, k) => n + k);

  return (
    <Iso
      svgRef={ref}
      viewBox="-222 -92 356 282"
      label="kennel's doghouse with its door open, and Claude, Codex, Gemini and a shell queued up the path, going in one by one."
      className={className}
    >
      {/* The ground, and the path up to the door. */}
      <g stroke={LINE} strokeLinejoin="round">
        <polygon fill={FACES[0]} points={poly([PLATE.x0, PLATE.y0, 0], [PLATE.x1, PLATE.y0, 0], [PLATE.x1, PLATE.y1, 0], [PLATE.x0, PLATE.y1, 0])} />
        <polygon
          fill={FACES[1]}
          points={poly([PLATE.x1, PLATE.y0, 0], [PLATE.x1, PLATE.y1, 0], [PLATE.x1, PLATE.y1, -PLATE.h], [PLATE.x1, PLATE.y0, -PLATE.h])}
        />
        <polygon
          fill={FACES[2]}
          points={poly([PLATE.x0, PLATE.y1, 0], [PLATE.x1, PLATE.y1, 0], [PLATE.x1, PLATE.y1, -PLATE.h], [PLATE.x0, PLATE.y1, -PLATE.h])}
        />
      </g>
      <g stroke={LINE} strokeDasharray="3 3">
        <polyline points={poly([DOOR.x0 - 0.3, D, 0], [DOOR.x0 - 0.3, PLATE.y1, 0])} />
        <polyline points={poly([DOOR.x1 + 0.3, D, 0], [DOOR.x1 + 0.3, PLATE.y1, 0])} />
      </g>

      {/* The house: its side, its front up into the gable, the roof. */}
      <g stroke={LINE} strokeLinejoin="round">
        <polygon fill={FACES[1]} points={poly([W, 0, 0], [W, D, 0], [W, D, H], [W, 0, H])} />
        <polygon fill={FACES[2]} points={poly([0, D, 0], [W, D, 0], [W, D, H], [W / 2, D, RIDGE], [0, D, H])} />
        <polygon fill={FACES[0]} points={poly([-EAVE, -EAVE, EAVE_Z], [-EAVE, D + EAVE, EAVE_Z], [W / 2, D + EAVE, RIDGE], [W / 2, -EAVE, RIDGE])} />
        <polygon fill={FACES[0]} points={poly([W / 2, -EAVE, RIDGE], [W / 2, D + EAVE, RIDGE], [W + EAVE, D + EAVE, EAVE_Z], [W + EAVE, -EAVE, EAVE_Z])} />
        <polygon
          fill={FACES[1]}
          points={poly([W + EAVE, -EAVE, EAVE_Z], [W + EAVE, D + EAVE, EAVE_Z], [W + EAVE, D + EAVE, EAVE_Z - FASCIA], [W + EAVE, -EAVE, EAVE_Z - FASCIA])}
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
        {/* The door: an open, dark arch. */}
        <polygon
          fill="color-mix(in oklab, var(--foreground) 22%, var(--background))"
          points={arch(DOOR.x0, DOOR.x1, DOOR.side)
            .map(([x, z]) => p(x, D, z))
            .join(" ")}
        />
      </g>
      <text transform={onFront(W / 2 - 0.97, D, H - 0.75)} className="fill-chalk font-mono" fontSize={8} stroke="none">
        kennel
      </text>

      {/* The queue, back to front so the nearer ones cover the farther. */}
      <AnimatePresence initial={false}>
        {[...queue].reverse().map((id) => {
          const k = id - n;
          const to = shift(slotY(k) - slotY(0));
          const from = shift(slotY(k + 1) - slotY(0));
          const name = AGENTS[id % AGENTS.length];
          return (
            <motion.g
              key={id}
              initial={{ opacity: 0, x: shift(slotY(SLOTS) - slotY(0)).x, y: shift(slotY(SLOTS) - slotY(0)).y }}
              animate={{ opacity: 1, x: to.x, y: [from.y, (from.y + to.y) / 2 - 9, to.y] }}
              exit={{ opacity: 0, x: shift(-0.9).x, y: [to.y, shift(-0.45, 0.45).y, shift(-0.9).y], transition: { duration: 0.45, ease: "easeIn" } }}
              transition={{ duration: 0.45, ease: "easeOut", opacity: { duration: 0.3 } }}
            >
              <Box from={[cx0, slotY(0), 0]} to={[cx0 + BLOCK, slotY(0) + BLOCK, BLOCK]} />
              <g transform={onTop(xc - 15 / S / 2, slotY(0) + BLOCK / 2 - 15 / S / 2, BLOCK)} className="text-chalk">
                <Mark name={name} size={15} />
              </g>
            </motion.g>
          );
        })}
      </AnimatePresence>
    </Iso>
  );
}
