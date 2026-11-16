"use client";

import { useEffect, useId, useState } from "react";
import { Mark } from "@/components/agents/logos";
import { Box, FACES, Iso, LINE, onFront, onTop, p, poly } from "@/components/ui/iso";
import { lowPower } from "@/lib/gpu";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";

// The kennel itself, a doghouse with its door open, and the agent CLIs
// queued up the path. Each beat the front one crouches, hops to the
// threshold and slides in through the door (cut off where the wall is), the
// light comes on inside, the line hops up one after another, and a new one
// drops into the dashed slot at the back. Runs only while on screen; with
// reduced motion they wait in line.

const S = 15;
const AGENTS = ["claude", "codex", "gemini", "bash"];
const CYCLE = 2.5;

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
const PLATE = { x0: -1.4, x1: W + 1.6, y0: -1.2, y1: D + 1.5 + 2 * SLOT + BLOCK + 1, h: 0.4 };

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

const clamp = (v: number) => Math.min(1, Math.max(0, v));
const lerp = (a: number, b: number, u: number) => a + (b - a) * u;
const inOut = (u: number) => (u < 0.5 ? 2 * u * u : 1 - (-2 * u + 2) ** 2 / 2);

// Squash after landing at `t0`: a damped wobble, positive is flatter.
const wobble = (t: number, t0: number, a = 0.24) => (t < t0 ? 0 : a * Math.exp(-(t - t0) * 9) * Math.cos((t - t0) * 22));

// One hop from y `a` to `b` taking off at `t0`: a crouch first, stretched in
// the air, a wobble on landing. Returns where the block is and its squash.
function hop(t: number, t0: number, a: number, b: number, d = 0.36, height = 0.7) {
  if (t < t0) return { y: a, z: 0, s: 0.18 * inOut(clamp((t - (t0 - 0.16)) / 0.16)) };
  if (t < t0 + d) {
    const u = (t - t0) / d;
    return { y: lerp(a, b, inOut(u)), z: 4 * height * u * (1 - u), s: -0.1 * Math.sin(Math.PI * u) };
  }
  return { y: b, z: 0, s: wobble(t, t0 + d) };
}

type Pose = { id: number; y: number; z: number; s: number; o: number };

// Everyone on the path at `t` seconds, back to front.
function poses(t: number): { blocks: Pose[]; ghost: number; light: number } {
  const c = Math.floor(t / CYCLE);
  const u = t - c * CYCLE;

  // The front one: to the threshold, then in.
  const front = hop(u, 0.24, slotY(0), D + 0.1);
  const slide = inOut(clamp((u - 0.72) / 0.42));
  const inside = { id: c, ...front, y: lerp(front.y, D - BLOCK - 0.1, slide), o: 1 };

  // The two behind it hop up one after the other.
  const second = { id: c + 1, ...hop(u, 0.86, slotY(1), slotY(0)), o: 1 };
  const third = { id: c + 2, ...hop(u, 1.02, slotY(2), slotY(1)), o: 1 };

  // A new one drops in from above into the slot they left.
  const t0 = 1.42;
  const fall = clamp((u - t0) / 0.38);
  const last = { id: c + 3, y: slotY(2), z: 4.5 * (1 - fall * fall), s: wobble(u, t0 + 0.38, 0.3), o: clamp((u - t0) / 0.16) };

  const ghost = clamp((u - 1.2) / 0.2) * (u < t0 + 0.38 ? 1 : 0);
  const light = u < 1.0 ? 0 : clamp((u - 1.0) / 0.12) * Math.exp(-Math.max(0, u - 1.12) * 2.6);
  return { blocks: [...(u >= t0 ? [last] : []), third, second, inside], ghost, light };
}

function Agent({ pose, clip }: { pose: Pose; clip: string }) {
  const xc = W / 2;
  const yc = pose.y + BLOCK / 2;
  const half = (BLOCK * (1 + pose.s / 2)) / 2;
  const x0 = xc - half;
  const x1 = xc + half;
  const y0 = Math.max(yc - half, D);
  const y1 = yc + half;
  if (y1 <= D + 0.02) return null;
  const z0 = pose.z;
  const z1 = z0 + BLOCK * (1 - pose.s);
  const m = 15 / S / 2;
  return (
    <g opacity={pose.o}>
      <Box from={[x0, y0, z0]} to={[x1, y1, z1]} />
      <clipPath id={clip}>
        <polygon points={poly([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1])} />
      </clipPath>
      <g clipPath={`url(#${clip})`}>
        <g transform={onTop(xc - m, yc - m, z1)} className="text-chalk">
          <Mark name={AGENTS[pose.id % AGENTS.length]} size={15} />
        </g>
      </g>
    </g>
  );
}

// The clock: seconds of motion so far, ticking only while `live`. Each tick
// redraws the whole drawing, so it ticks at most 60 a second (not a fast
// screen's 120), and 30 on a phone or a small machine.
function useClock(live: boolean) {
  const [t, setT] = useState(0);
  useEffect(() => {
    if (!live) return;
    const step = (lowPower() ? 1000 / 30 : 1000 / 60) - 2;
    let raf = 0;
    let last = performance.now();
    const tick = (now: number) => {
      raf = requestAnimationFrame(tick);
      if (now - last < step) return;
      // A long gap (a dropped frame, a background tab) counts as one frame.
      setT((x) => x + Math.min(now - last, 50) / 1000);
      last = now;
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [live]);
  return t;
}

export function Homecoming({ className = "" }: { className?: string }) {
  const [ref, on] = useVisible<SVGSVGElement>();
  const reduce = usePrefersReducedMotion();
  const live = on && !reduce;
  const clip = useId().replace(/:/g, "");
  const { blocks, ghost, light } = poses(useClock(live));
  const cx0 = W / 2 - BLOCK / 2;
  const door = arch(DOOR.x0, DOOR.x1, DOOR.side)
    .map(([x, z]) => p(x, D, z))
    .join(" ");

  return (
    <Iso
      svgRef={ref}
      viewBox="-222 -92 356 282"
      label="kennel's doghouse with its door open, and Claude, Codex, Gemini and a shell queued up the path, going in one by one."
      className={className}
    >
      {/* The ground, and the path up to the door. */}
      <g stroke={LINE} strokeLinejoin="round">
        <polygon
          fill={FACES[0]}
          points={poly([PLATE.x0, PLATE.y0, 0], [PLATE.x1, PLATE.y0, 0], [PLATE.x1, PLATE.y1, 0], [PLATE.x0, PLATE.y1, 0])}
        />
        <polygon
          fill={FACES[1]}
          points={poly(
            [PLATE.x1, PLATE.y0, 0],
            [PLATE.x1, PLATE.y1, 0],
            [PLATE.x1, PLATE.y1, -PLATE.h],
            [PLATE.x1, PLATE.y0, -PLATE.h],
          )}
        />
        <polygon
          fill={FACES[2]}
          points={poly(
            [PLATE.x0, PLATE.y1, 0],
            [PLATE.x1, PLATE.y1, 0],
            [PLATE.x1, PLATE.y1, -PLATE.h],
            [PLATE.x0, PLATE.y1, -PLATE.h],
          )}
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
        {/* The door: an open, dark arch. */}
        <polygon fill="color-mix(in oklab, var(--foreground) 22%, var(--background))" points={door} />
      </g>
      <text transform={onFront(W / 2 - 0.97, D, H - 0.75)} className="fill-chalk font-mono" fontSize={8} stroke="none">
        kennel
      </text>

      {/* The light inside, on for a moment once someone is in. */}
      {light > 0 && <polygon fill="oklch(1 0 0)" opacity={0.4 * light} stroke="none" points={door} />}

      {/* The slot at the back waiting for the next one, then the queue,
          back to front so the nearer ones cover the farther. */}
      {ghost > 0 && (
        <g opacity={ghost}>
          <Box dashed from={[cx0, slotY(2), 0]} to={[cx0 + BLOCK, slotY(2) + BLOCK, BLOCK]} />
        </g>
      )}
      {blocks.map((pose) => (
        <Agent key={pose.id} pose={pose} clip={`${clip}-${pose.id}`} />
      ))}
    </Iso>
  );
}
