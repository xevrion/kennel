"use client";

import { animate, motion, useMotionValue, useTransform } from "motion/react";
import { useEffect } from "react";
import { onFront, onTop, p, poly } from "@/components/ui/iso";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";

// Two accounts, side by side, as pieces of the app in kennel's own colours
// (its dark theme in the dark, kennel light in the light): two folders,
// each a pocket with its back cover and tab, its name on its front, its
// tab row on top and a badge for which account it is. Out of the work folder
// its environment lifts on a card of its own, holds, and settles back in,
// only while on screen; with reduced motion it stays out.

const S = 15;
const XY = (x: number, y: number, z: number) => p(x, y, z).replace(",", " ");

const FW = 9; // a folder's width, along x
const FD = 5; // its depth, along y
const BODY = 0.9; // the pocket's height
const COVER = 0.32; // the back cover's thickness
const GAP = 1.6;
const LIFT = 3.7; // how far the env card rises out of the pocket

const FOLDERS = [
  { x: 0, name: "acme", badge: "work", tab: "billing api", agent: "claude", colour: "var(--k-work)" },
  { x: FW + GAP, name: "side", badge: "personal", tab: "blog", agent: "codex", colour: "var(--k-personal)" },
] as const;

// kennel's dark theme in the dark, kennel light in the light
// (desktop/src/ui/palettes.rs); work and personal take two theme accents.
const COLOURS =
  "[--k-top:#eff1f5] [--k-front:#e3e6ed] [--k-right:#d5d9e2] [--k-fg:#2b2d42] [--k-muted:#4c4f69] [--k-work:#2e7de9] [--k-personal:#2f8a1e] [--k-edge:rgb(0_0_0/0.18)] " +
  "dark:[--k-top:#1a1a1c] dark:[--k-front:#121213] dark:[--k-right:#0c0c0d] dark:[--k-fg:#edece7] dark:[--k-muted:#a4a39d] dark:[--k-work:#7aa2f7] dark:[--k-personal:#7ed9a0] dark:[--k-edge:rgb(255_255_255/0.16)]";

type V3 = [number, number, number];

function Slab({ from: [x0, y0, z0], to: [x1, y1, z1], top = "var(--k-top)", edge = "var(--k-edge)" }: { from: V3; to: V3; top?: string; edge?: string }) {
  return (
    <g stroke={edge} strokeLinejoin="round">
      <polygon fill="var(--k-right)" points={poly([x1, y0, z1], [x1, y1, z1], [x1, y1, z0], [x1, y0, z0])} />
      <polygon fill="var(--k-front)" points={poly([x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0])} />
      <polygon fill={top} points={poly([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1])} />
    </g>
  );
}

// The folder's back cover, standing at the back of the pocket: a board
// with the folder's tab rising at its left.
const coverOutline = (x: number): [number, number][] => [
  [x, BODY],
  [x, 2.35],
  [x + 2.5, 2.35],
  [x + 3.05, 1.9],
  [x + FW, 1.9],
  [x + FW, BODY],
];

function Folder({ f }: { f: (typeof FOLDERS)[number] }) {
  const { x } = f;
  const out = coverOutline(x);
  const back = 0;
  const front = COVER;
  return (
    <g>
      {/* The back cover: its top edge and right side, then its face. */}
      <g stroke="var(--k-edge)" strokeLinejoin="round">
        {out.slice(1, -1).map(([px, pz], i) => {
          const [qx, qz] = out[i + 2];
          return <polygon key={i} fill="var(--k-top)" points={poly([px, back, pz], [qx, back, qz], [qx, front, qz], [px, front, pz])} />;
        })}
        <polygon fill="var(--k-right)" points={poly([x + FW, back, 1.9], [x + FW, front, 1.9], [x + FW, front, BODY], [x + FW, back, BODY])} />
        <polygon fill="var(--k-front)" points={out.map(([px, pz]) => XY(px, front, pz)).join(" ")} />
      </g>

      {/* The pocket, its name on its front, its tab row and its badge. */}
      <Slab from={[x, front, 0]} to={[x + FW, FD, BODY]} />
      <g transform={onFront(x + 0.45, FD, BODY)} stroke="none">
        <text x={0} y={10.5} className="font-mono" fontSize={8.5} fill="var(--k-fg)">
          {f.name}
        </text>
      </g>
      <Slab from={[x + 0.45, front + 0.5, BODY]} to={[x + FW - 0.45, front + 2.1, BODY + 0.2]} />
      <g transform={onTop(x + 0.45, front + 0.5, BODY + 0.2)} stroke="none">
        <circle cx={11} cy={12} r={3.2} stroke="var(--k-muted)" strokeWidth={1.4} fill="none" />
        <text x={21} y={15} className="font-mono" fontSize={8.5} fill="var(--k-fg)">
          {f.tab}
        </text>
        <text x={(FW - 0.9) * S - 8} y={15} textAnchor="end" className="font-mono" fontSize={7.5} fill="var(--k-muted)">
          {f.agent}
        </text>
      </g>
      <g transform={onTop(x + 0.45, front + 2.7, BODY)} stroke="none">
        <rect
          x={0}
          y={0}
          width={f.badge.length * 4.6 + 10}
          height={12}
          rx={3}
          fill={`color-mix(in oklab, ${f.colour} 22%, transparent)`}
          stroke={f.colour}
          strokeWidth={1}
        />
        <text x={5} y={8.8} className="font-mono" fontSize={7.5} fill="var(--k-fg)">
          {f.badge}
        </text>
      </g>
    </g>
  );
}

// The work folder's environment, on a card that lifts out of the pocket.
const ENV = { x0: 0.8, x1: 7.2, y0: 2.75, y1: 4.6, z: BODY + 0.2 };

export function AccountsArt() {
  const [ref, on] = useVisible<SVGSVGElement>();
  const reduce = usePrefersReducedMotion();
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
        await wait(600);
        if (stop) break;
        anim = animate(t, 1, { type: "spring", bounce: 0.25, duration: 0.9 });
        await anim;
        await wait(3600);
        if (stop) break;
        anim = animate(t, 0, { duration: 0.6, ease: [0.45, 0, 0.25, 1] });
        await anim;
        await wait(1000);
      }
    })();
    return () => {
      stop = true;
      anim?.stop();
    };
  }, [on, reduce, t]);

  const lift = useTransform(t, (v) => (1 - v) * LIFT * S);
  const shown = useTransform(t, [0, 0.25], [0, 1]);
  const drops = useTransform(t, (v) => {
    const z = ENV.z + v * LIFT;
    return [
      [ENV.x0, ENV.y1],
      [ENV.x1, ENV.y1],
      [ENV.x1, ENV.y0],
    ]
      .map(([x, y]) => `M ${XY(x, y, z)} L ${XY(x, y, BODY + 0.2)}`)
      .join(" ");
  });
  const top = ENV.z + LIFT;

  return (
    <svg
      ref={ref}
      viewBox="-70 -60 330 250"
      className={`h-full w-auto max-w-full overflow-visible ${COLOURS}`}
      fill="none"
      strokeWidth={1}
      aria-hidden
    >
      {FOLDERS.map((f) => (
        <Folder key={f.name} f={f} />
      ))}

      {/* The env card: drawn lifted, moved down by how far it hasn't risen. */}
      <motion.path d={drops} stroke="var(--k-work)" strokeOpacity={0.55} strokeDasharray="3 3" style={{ opacity: shown }} />
      <motion.g style={{ y: lift, opacity: shown }}>
        <Slab from={[ENV.x0, ENV.y0, top]} to={[ENV.x1, ENV.y1, top + 0.18]} edge="var(--k-work)" />
        <g transform={onTop(ENV.x0, ENV.y0, top + 0.18)} stroke="none">
          <text x={9} y={14} className="font-mono" fontSize={7.5} fill="var(--k-fg)">
            CLAUDE_CONFIG_DIR
          </text>
          <text x={9} y={25} className="font-mono" fontSize={7.5} fill="var(--k-muted)">
            =~/.claude-work
          </text>
        </g>
      </motion.g>
    </svg>
  );
}
