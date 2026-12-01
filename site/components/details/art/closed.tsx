"use client";

import { AnimatePresence, motion } from "motion/react";
import { Box, onTop, poly } from "@/components/ui/iso";
import { APP, Slab, Spinner, useBeats } from "./queue";

// Close the window, not the work: kennel's window floats over its agents
// like a lid. It closes (all that stays is its dashed outline) and the
// agents under it keep working. When one waits on you, kennel's icon in
// the panel's tray gets its amber dot, which pings, and its menu opens:
// the app's own rows (desktop/src/tray/mod.rs).

const LID = { x0: 0, x1: 15, y0: 0, y1: 6.8, z0: 3.1, z1: 3.5 };
const AGENTS = [0.9, 3.4, 5.9];
const CUBE = 1.6;
const AY = 1.7;
// The panel along the front, and kennel's icon in its tray.
const BAR = { x0: 0, x1: 15, y0: 7.6, y1: 9, z: 0.4 };
const ICON = { x: 11.6, y: 7.9 };
// The menu, hovering over the tray.
const MENU = { x0: 9.4, x1: 14.9, y0: 2.6, y1: 7.2, z: 1.2 };

// Beats: open, closing, closed and working, one waits on you, back open.
const BEATS = [2200, 900, 1400, 3400, 900] as const;

export function ClosedArt() {
  const { beat, setRef } = useBeats(BEATS, 3);
  const open = beat === 0 || beat === 4;
  const waits = beat === 3;

  return (
    <svg
      ref={setRef}
      viewBox="-124 -60 326 248"
      className={`h-full w-auto max-w-full overflow-visible ${APP}`}
      fill="none"
      strokeWidth={1}
      style={{ "--iso-line": "var(--k-muted)" } as React.CSSProperties}
      aria-hidden
    >
      {/* Where the window stands, open or not. */}
      <g stroke="var(--k-muted)" strokeOpacity={0.55} strokeDasharray="3 4">
        <polygon points={poly([LID.x0, LID.y0, 0], [LID.x1, LID.y0, 0], [LID.x1, LID.y1, 0], [LID.x0, LID.y1, 0])} />
        <polyline points={poly([LID.x0, LID.y1, LID.z0], [LID.x0, LID.y1, 0])} />
        <polyline points={poly([LID.x1, LID.y1, LID.z0], [LID.x1, LID.y1, 0])} />
        <polyline points={poly([LID.x1, LID.y0, LID.z0], [LID.x1, LID.y0, 0])} />
      </g>

      {/* The window's outline, all that's left of it once it's closed;
          behind everything else. */}
      <motion.g animate={{ opacity: open ? 0 : 0.6 }} transition={{ duration: 0.6 }}>
        <Box from={[LID.x0, LID.y0, LID.z0]} to={[LID.x1, LID.y1, LID.z1]} dashed />
      </motion.g>

      {/* The agents, working whether the window is there or not. */}
      {AGENTS.map((x, i) => {
        const waiting = waits && i === 1;
        const cx = x + CUBE / 2;
        const cy = AY + CUBE / 2;
        return (
          <g key={x}>
            <Slab from={[x, AY, 0]} to={[x + CUBE, AY + CUBE, CUBE]} />
            {waiting ? (
              <g transform={onTop(cx, cy, CUBE)}>
                <circle r={4.6} stroke="var(--k-warn)" strokeWidth={1.5} />
                <circle r={1.8} fill="var(--k-warn)" />
              </g>
            ) : (
              <Spinner x={cx} y={cy} z={CUBE} r={4.2} />
            )}
          </g>
        );
      })}

      {/* The panel, its tray, and kennel's icon in it. */}
      <Slab from={[BAR.x0, BAR.y0, 0]} to={[BAR.x1, BAR.y1, BAR.z]} />
      <g transform={onTop(9.2, BAR.y0 + 0.3, BAR.z)} stroke="var(--k-muted)" strokeOpacity={0.6} strokeWidth={1.2}>
        <rect x={0} y={4} width={9} height={9} rx={2} />
        <circle cx={22} cy={8.5} r={4.5} />
      </g>
      <g transform={onTop(ICON.x, ICON.y, BAR.z)} stroke="var(--k-fg)" strokeWidth={1.3}>
        <rect x={6} y={1} width={11} height={8} rx={1.6} strokeOpacity={0.35} />
        <rect x={4} y={4} width={11} height={8} rx={1.6} strokeOpacity={0.6} />
        <rect x={2} y={7} width={11} height={8} rx={1.6} fill="var(--k-bg)" />
        {waits && (
          <g transform="translate(17 1)">
            <circle r={3} fill="var(--k-warn)" stroke="var(--k-bg)" strokeWidth={1.2} />
            <circle r={3} stroke="var(--k-warn)" strokeWidth={1} fill="none">
              <animate attributeName="r" values="3;10" dur="1.4s" repeatCount="indefinite" />
              <animate attributeName="opacity" values="0.9;0" dur="1.4s" repeatCount="indefinite" />
            </circle>
          </g>
        )}
      </g>
      <g transform={onTop(13.4, BAR.y0 + 0.25, BAR.z)} stroke="none">
        <text x={0} y={12} className="font-mono" fontSize={8} fill="var(--k-muted)">
          14:02
        </text>
      </g>

      {/* The tray's menu, open over it while one waits. */}
      <AnimatePresence>
        {waits && (
          <motion.g
            initial={{ opacity: 0, y: 10 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: 6 }}
            transition={{ type: "spring", bounce: 0.2, duration: 0.5 }}
          >
            <polyline
              points={poly([ICON.x + 0.8, MENU.y1, MENU.z], [ICON.x + 0.8, MENU.y1, BAR.z])}
              stroke="var(--k-muted)"
              strokeDasharray="2 3"
            />
            <Slab from={[MENU.x0, MENU.y0, MENU.z]} to={[MENU.x1, MENU.y1, MENU.z + 0.18]} edge="var(--k-edge)" />
            <g transform={onTop(MENU.x0 + 0.4, MENU.y0 + 0.15, MENU.z + 0.18)} stroke="none" className="font-mono">
              <text x={0} y={12} fontSize={8} fill="var(--k-fg)">
                Show Kennel
              </text>
              <text x={0} y={28} fontSize={6.5} fill="var(--k-muted)">
                Waiting on You
              </text>
              <text x={0} y={41} fontSize={8} fill="var(--k-fg)">
                ws leak <tspan fill="var(--k-muted)">· Claude</tspan>
              </text>
              <line x1={-2} x2={76} y1={51} y2={51} stroke="var(--k-edge)" />
              <text x={0} y={64} fontSize={8} fill="var(--k-fg)">
                Sleep Idle Tabs
              </text>
            </g>
          </motion.g>
        )}
      </AnimatePresence>

      {/* The window: there, then gone, its outline kept. */}
      <motion.g animate={{ opacity: open ? 1 : 0 }} transition={{ duration: open ? 0.5 : 0.8, ease: "easeInOut" }}>
        <Slab from={[LID.x0, LID.y0, LID.z0]} to={[LID.x1, LID.y1, LID.z1]} />
        <g stroke="var(--k-edge)">
          <polyline points={poly([LID.x0 + 0.3, 1.1, LID.z1], [LID.x1 - 0.3, 1.1, LID.z1])} />
          <polyline points={poly([4.4, 1.1, LID.z1], [4.4, LID.y1 - 0.3, LID.z1])} />
        </g>
        <g transform={onTop(0.5, 0.25, LID.z1)} stroke="none">
          <text x={0} y={10} className="font-mono" fontSize={7.5} fill="var(--k-muted)">
            kennel
          </text>
        </g>
        {[0, 1, 2].map((k) => (
          <g key={k}>
            <Spinner x={1.05} y={1.9 + k * 1.15} z={LID.z1} r={3} />
            <polygon
              points={poly(
                [1.6, 1.6 + k * 1.15, LID.z1],
                [3.9, 1.6 + k * 1.15, LID.z1],
                [3.9, 2.2 + k * 1.15, LID.z1],
                [1.6, 2.2 + k * 1.15, LID.z1],
              )}
              fill="var(--k-row)"
            />
          </g>
        ))}
      </motion.g>
    </svg>
  );
}
