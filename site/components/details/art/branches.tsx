"use client";

import { animate, motion, useMotionValue, useTransform } from "motion/react";
import { useEffect } from "react";
import { onTop, p, poly } from "@/components/ui/iso";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";

// Branches and worktrees, as pieces of the app in kennel's own colours (its
// dark theme in the dark, kennel light in the light): a plate for the
// project on main, its tab row showing its branch and a line of commits;
// and behind it a second plate, the worktree, that rises off the floor
// with the "fix login" tab on it while a branch line forks up to it from a
// commit on main. It rises, holds, and settles back, only while on screen;
// with reduced motion it stays risen.

const S = 15;
const XY = (x: number, y: number, z: number) => p(x, y, z).replace(",", " ");

// The main plate, and the worktree's plate behind it.
const M = { x0: 0, x1: 11, y0: 0, y1: 4.6, h: 0.4 };
const W = { x0: 4.4, x1: 15, y0: -5.2, y1: -0.8, h: 0.4 };
const RISE = 2.4; // how high the worktree stands once made
const MAIN_Y = 3.45; // main's branch line, on its plate
const WT_Y = -1.75; // the worktree's branch line
const FORK_X = 9.6; // the commit it forks from, clear of the tab row
const COMMITS = [3.4, 5.5, 7.6, 9.6];
const WT_COMMITS = [11.6, 13.4];

// kennel's dark theme in the dark, kennel light in the light
// (desktop/src/ui/palettes.rs).
const COLOURS =
  "[--k-top:#eff1f5] [--k-front:#e3e6ed] [--k-right:#d5d9e2] [--k-fg:#2b2d42] [--k-muted:#4c4f69] [--k-accent:#7c2fd6] [--k-edge:rgb(0_0_0/0.18)] " +
  "dark:[--k-top:#1a1a1c] dark:[--k-front:#121213] dark:[--k-right:#0c0c0d] dark:[--k-fg:#edece7] dark:[--k-muted:#a4a39d] dark:[--k-accent:#ffa21a] dark:[--k-edge:rgb(255_255_255/0.16)]";

type V3 = [number, number, number];

// A box with the three faces you see, in the app's tones.
function Slab({ from: [x0, y0, z0], to: [x1, y1, z1], top = "var(--k-top)" }: { from: V3; to: V3; top?: string }) {
  return (
    <g stroke="var(--k-edge)" strokeLinejoin="round">
      <polygon fill="var(--k-right)" points={poly([x1, y0, z1], [x1, y1, z1], [x1, y1, z0], [x1, y0, z0])} />
      <polygon fill="var(--k-front)" points={poly([x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0])} />
      <polygon fill={top} points={poly([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1])} />
    </g>
  );
}

// A branch line along x on a plate's top, with its commits.
function Branch({ y, z, from, to, commits, colour }: { y: number; z: number; from: number; to: number; commits: number[]; colour: string }) {
  return (
    <g>
      <polyline points={poly([from, y, z], [to, y, z])} stroke={colour} strokeWidth={1.6} strokeLinecap="round" />
      {commits.map((x) => (
        <g key={x} transform={onTop(x, y, z)}>
          <circle r={3.2} fill="var(--k-top)" stroke={colour} strokeWidth={1.4} />
        </g>
      ))}
    </g>
  );
}

export function BranchesArt() {
  const [ref, on] = useVisible<SVGSVGElement>();
  const reduce = usePrefersReducedMotion();
  // 0: not made yet, on the floor and faint; 1: risen, a tab on it.
  const t = useMotionValue(reduce ? 1 : 0);

  useEffect(() => {
    if (reduce) {
      t.set(1);
      return;
    }
    if (!on) return;
    let stop = false;
    let anim: { stop: () => void } | null = null;
    const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
    (async () => {
      while (!stop) {
        await wait(500);
        if (stop) break;
        anim = animate(t, 1, { type: "spring", bounce: 0.2, duration: 1.1 });
        await anim;
        await wait(3600);
        if (stop) break;
        anim = animate(t, 0, { duration: 0.7, ease: [0.45, 0, 0.25, 1] });
        await anim;
        await wait(900);
      }
    })();
    return () => {
      stop = true;
      anim?.stop();
    };
  }, [on, reduce, t]);

  const z = useTransform(t, (v) => v * RISE);
  const lift = useTransform(z, (v) => (RISE - v) * S);
  const shown = useTransform(t, [0, 0.35], [0, 1]);
  // The fork draws in as the plate rises.
  const fork = useTransform(t, [0.15, 1], [0, 1]);
  const drops = useTransform(z, (v) =>
    [
      [W.x0, W.y1],
      [W.x1, W.y1],
      [W.x1, W.y0],
    ]
      .map(([x, y]) => `M ${XY(x, y, v)} L ${XY(x, y, 0)}`)
      .join(" "),
  );
  const forkD = useTransform(z, (v) => {
    const top = v + W.h;
    return `M ${XY(FORK_X, MAIN_Y, M.h)} C ${XY(FORK_X, MAIN_Y - 2.4, M.h + 0.2)} ${XY(FORK_X, WT_Y + 1.6, top + 0.4)} ${XY(FORK_X + 0.6, WT_Y, top)}`;
  });

  return (
    <svg
      ref={ref}
      viewBox="-64 -62 332 186"
      className={`h-full w-auto max-w-full overflow-visible ${COLOURS}`}
      fill="none"
      strokeWidth={1}
      aria-hidden
    >
      {/* Where the worktree will stand, and its drops to the floor. */}
      <polygon
        points={poly([W.x0, W.y0, 0], [W.x1, W.y0, 0], [W.x1, W.y1, 0], [W.x0, W.y1, 0])}
        stroke="var(--k-edge)"
        strokeDasharray="4 4"
      />
      <motion.path d={drops} stroke="var(--k-edge)" strokeDasharray="3 3" style={{ opacity: shown }} />

      {/* The worktree: drawn risen, and moved down by how far it hasn't
          risen yet. */}
      <motion.g style={{ y: lift, opacity: shown }}>
        <Slab from={[W.x0, W.y0, RISE]} to={[W.x1, W.y1, RISE + W.h]} />
        <Slab from={[W.x0 + 0.5, W.y0 + 0.45, RISE + W.h]} to={[W.x1 - 0.5, W.y0 + 2.55, RISE + W.h + 0.22]} />
        <g transform={onTop(W.x0 + 0.5, W.y0 + 0.45, RISE + W.h + 0.22)} stroke="none">
          {/* The working spinner, the tab's name, and its worktree. */}
          <g transform="translate(11 11)">
            <path d="M 0 -3.6 A 3.6 3.6 0 1 1 -3.6 0" stroke="var(--k-accent)" strokeWidth={1.5} strokeLinecap="round" fill="none">
              <animateTransform attributeName="transform" type="rotate" from="0" to="360" dur="1s" repeatCount="indefinite" />
            </path>
          </g>
          <text x={21} y={14} className="font-mono" fontSize={8.5} fill="var(--k-fg)">
            fix login
          </text>
          <text x={(W.x1 - W.x0 - 1) * S - 8} y={14} textAnchor="end" className="font-mono" fontSize={7.5} fill="var(--k-muted)">
            worktree
          </text>
          <rect x={20} y={21.5} width={48} height={10} rx={2} fill="color-mix(in oklab, var(--k-accent) 16%, transparent)" />
          <text x={24} y={29} className="font-mono" fontSize={7.5} fill="var(--k-fg)">
            fix/login
          </text>
        </g>
        <Branch y={WT_Y} z={RISE + W.h} from={FORK_X + 0.6} to={W.x1 - 0.5} commits={WT_COMMITS} colour="var(--k-accent)" />
      </motion.g>

      {/* The project on main. */}
      <Slab from={[M.x0, M.y0, 0]} to={[M.x1, M.y1, M.h]} />
      <Slab from={[M.x0 + 0.5, M.y0 + 0.45, M.h]} to={[M.x1 - 2.6, M.y0 + 2.55, M.h + 0.22]} />
      <g transform={onTop(M.x0 + 0.5, M.y0 + 0.45, M.h + 0.22)} stroke="none">
        <circle cx={11} cy={11} r={3.2} stroke="var(--k-muted)" strokeWidth={1.4} fill="none" />
        <text x={21} y={14} className="font-mono" fontSize={8.5} fill="var(--k-fg)">
          rate limiter
        </text>
        <rect x={20} y={21.5} width={28} height={10} rx={2} fill="color-mix(in oklab, var(--k-fg) 10%, transparent)" />
        <text x={24} y={29} className="font-mono" fontSize={7.5} fill="var(--k-fg)">
          main
        </text>
        <text x={53} y={29} className="font-mono" fontSize={7.5} fill="var(--k-muted)">
          ~/Coding/api
        </text>
      </g>
      <Branch y={MAIN_Y} z={M.h} from={2} to={M.x1 - 0.8} commits={COMMITS} colour="var(--k-muted)" />
      <g transform={onTop(0.55, MAIN_Y + 0.2, M.h)} stroke="none">
        <text x={0} y={2} className="font-mono" fontSize={7.5} fill="var(--k-muted)">
          main
        </text>
      </g>

      {/* The fork, from a commit on main up to the worktree. */}
      <motion.path d={forkD} stroke="var(--k-accent)" strokeWidth={1.6} strokeLinecap="round" style={{ pathLength: fork, opacity: shown }} />
    </svg>
  );
}
