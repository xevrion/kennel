"use client";

import { animate, motion, useMotionValue, useTransform } from "motion/react";
import { useEffect, useRef, useState } from "react";
import { onTop, poly } from "@/components/ui/iso";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";

// Queue the next message: kennel's window lying flat, a tab working in it,
// and the message you queued hovering over its slot. The turn ends, the
// message drops into the slot and goes in, the tab works again, and the
// next one you type comes to hover. In kennel's own colours (the kennel
// theme on a dark page, kennel light on a light one).

// kennel's palettes (desktop/src/ui/palettes.rs), as variables the drawings
// share: kennel light by default, kennel in the dark.
export const APP = [
  "[--k-bg:#eff1f5] [--k-side:#e6e9ef] [--k-deep:#d7dbe4] [--k-fg:#2b2d42] [--k-muted:#4c4f69] [--k-accent:#a85400] [--k-ok:#2f8a1e] [--k-warn:#a85400] [--k-done:#1e66f5] [--k-edge:rgb(0_0_0/0.2)] [--k-row:rgb(0_0_0/0.05)]",
  "dark:[--k-bg:#141415] dark:[--k-side:#0e0e0f] dark:[--k-deep:#08080a] dark:[--k-fg:#edece7] dark:[--k-muted:#a4a39d] dark:[--k-accent:#ffa21a] dark:[--k-ok:#7ed9a0] dark:[--k-warn:#ffa21a] dark:[--k-done:#8ab4ff] dark:[--k-edge:rgb(255_255_255/0.2)] dark:[--k-row:rgb(255_255_255/0.06)]",
].join(" ");

export const S = 15;

// A box in the app's colours: its top, its right side and its front.
export function Slab({
  from: [x0, y0, z0],
  to: [x1, y1, z1],
  top = "var(--k-bg)",
  edge = "var(--k-edge)",
}: {
  from: [number, number, number];
  to: [number, number, number];
  top?: string;
  edge?: string;
}) {
  return (
    <g stroke={edge} strokeLinejoin="round">
      <polygon fill="var(--k-deep)" points={poly([x1, y0, z1], [x1, y1, z1], [x1, y1, z0], [x1, y0, z0])} />
      <polygon fill="var(--k-side)" points={poly([x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0])} />
      <polygon fill={top} points={poly([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1])} />
    </g>
  );
}

// A spinner lying flat on a top, at (x, y, z), turning only while its
// drawing's animations run. In the working color, the theme's ink, as the
// app's: amber is only for a tab waiting on you.
export function Spinner({ x, y, z, r = 4 }: { x: number; y: number; z: number; r?: number }) {
  return (
    <g transform={onTop(x, y, z)}>
      <path
        d={`M 0 ${-r} A ${r} ${r} 0 1 1 ${-r} 0`}
        stroke="var(--k-fg)"
        strokeWidth={1.5}
        strokeLinecap="round"
        fill="none"
      >
        <animateTransform attributeName="transform" type="rotate" from="0" to="360" dur="1s" repeatCount="indefinite" />
      </path>
    </g>
  );
}

// Beats that play in turn while the drawing is on screen, and rest on
// `still` with reduced motion. Also pauses the SVG's own animations off
// screen.
export function useBeats(beats: readonly number[], still: number) {
  const [ref, on] = useVisible<SVGSVGElement>();
  const svg = useRef<SVGSVGElement | null>(null);
  const reduce = usePrefersReducedMotion();
  const [beat, setBeat] = useState(0);
  const live = on && !reduce;
  useEffect(() => {
    if (live) svg.current?.unpauseAnimations();
    else svg.current?.pauseAnimations();
  }, [live]);
  useEffect(() => {
    if (!live) return;
    const t = setTimeout(() => setBeat((b) => (b + 1) % beats.length), beats[beat]);
    return () => clearTimeout(t);
  }, [beat, live, beats]);
  const setRef = (el: SVGSVGElement | null) => {
    svg.current = el;
    ref.current = el;
  };
  return { beat: reduce ? still : beat, reduce, setRef };
}

// The window and what's on it.
const W = 14;
const D = 8.6;
const TOP = 0.45;
// The input under the tab, where a queued message lands, and the card.
const INPUT = { x0: 0.5, x1: 13.5, y0: 5.75, y1: 7.45 };
const SLOT = { x0: 1.6, x1: 13.25, y0: 5.95, y1: 7.25 };
const CARD_T = 0.18;
const HOVER = 1.05;

// Beats: waiting over the slot, the turn ends, it drops in, it goes in,
// the next one arrives.
const BEATS = [2400, 600, 900, 1300, 900] as const;

export function QueueArt() {
  const { beat, reduce, setRef } = useBeats(BEATS, 0);
  const z = useMotionValue(HOVER);
  const lift = useTransform(z, (v) => -v * S);
  const drops = useTransform(z, (v) =>
    [
      [SLOT.x0, SLOT.y1],
      [SLOT.x1, SLOT.y1],
      [SLOT.x1, SLOT.y0],
    ]
      .map(([x, y]) => `M ${poly([x, y, TOP + v])} L ${poly([x, y, TOP])}`)
      .join(" "),
  );
  const dropOn = useTransform(z, [0.15, 0.6], [0, 1]);
  // Gone once it has gone in, until the next one arrives.
  const cardOn = beat === 3 || beat === 4 ? 0 : 1;

  useEffect(() => {
    if (reduce) {
      z.set(HOVER);
      return;
    }
    if (beat === 0) {
      animate(z, HOVER, { type: "spring", bounce: 0.25, duration: 0.7 });
    } else if (beat === 2) {
      animate(z, 0, { type: "spring", bounce: 0.15, duration: 0.6 });
    } else if (beat === 4) {
      z.set(HOVER + 0.8);
    }
  }, [beat, reduce, z]);

  // The tab: working, then done the moment the turn ends, then working on
  // the message that went in.
  const done = beat === 1 || beat === 2;

  return (
    <svg
      ref={setRef}
      viewBox="-118 -14 306 190"
      className={`h-full w-auto max-w-full overflow-visible ${APP}`}
      fill="none"
      strokeWidth={1}
      aria-hidden
    >
      <Slab from={[0, 0, 0]} to={[W, D, TOP]} />

      {/* The folder, and the queue's key. */}
      <g transform={onTop(0.6, 0.55, TOP)} stroke="none">
        <path d="M0 2.5 V9 H10 V3.6 H5 L4 2.5 Z" stroke="var(--k-muted)" strokeWidth={1} strokeLinejoin="round" fill="none" />
        <text x={15} y={9} className="font-mono" fontSize={8} fill="var(--k-muted)">
          api
        </text>
      </g>
      <Key x={10.3} y={0.5} label="Alt" w={1.75} />
      <Key x={12.2} y={0.5} label="A" w={1.1} />

      {/* The tab, working. */}
      <polygon points={poly([0.4, 1.5, TOP], [W - 0.4, 1.5, TOP], [W - 0.4, 3.75, TOP], [0.4, 3.75, TOP])} fill="var(--k-row)" />
      {done ? (
        <circle r={2.6} transform={onTop(1.3, 2.15, TOP)} fill="var(--k-done)" style={{ transition: "opacity 200ms" }} />
      ) : (
        <Spinner x={1.3} y={2.15} z={TOP} r={3.4} />
      )}
      <g transform={onTop(2.1, 1.5, TOP)} stroke="none" className="font-mono">
        <text x={0} y={12} fontSize={8.5} fill="var(--k-fg)">
          fix login 500
        </text>
        <text x={0} y={24} fontSize={7} fill="var(--k-muted)">
          api
        </text>
      </g>

      {/* The input it waits over: a prompt, and the slot it lands in. */}
      <polygon
        points={poly([INPUT.x0, INPUT.y0, TOP], [INPUT.x1, INPUT.y0, TOP], [INPUT.x1, INPUT.y1, TOP], [INPUT.x0, INPUT.y1, TOP])}
        fill="var(--k-side)"
        stroke="var(--k-edge)"
        strokeLinejoin="round"
      />
      <g transform={onTop(0.75, INPUT.y0 + 0.2, TOP)} stroke="none">
        <text x={0} y={13} className="font-mono" fontSize={8.5} fill="var(--k-muted)">
          &gt;
        </text>
      </g>
      <polygon
        points={poly([SLOT.x0, SLOT.y0, TOP], [SLOT.x1, SLOT.y0, TOP], [SLOT.x1, SLOT.y1, TOP], [SLOT.x0, SLOT.y1, TOP])}
        stroke="var(--k-muted)"
        strokeOpacity={0.55}
        strokeDasharray="3 3"
      />

      {/* Where it will land. */}
      <motion.path d={drops} stroke="var(--k-accent)" strokeDasharray="2 3" style={{ opacity: dropOn }} strokeOpacity={0.7} />

      {/* The queued message. */}
      <motion.g style={{ y: lift }} animate={{ opacity: cardOn }} transition={{ duration: cardOn ? 0.5 : 0.4 }}>
        <Slab from={[SLOT.x0, SLOT.y0, TOP]} to={[SLOT.x1, SLOT.y1, TOP + CARD_T]} top="var(--k-bg)" edge="var(--k-accent)" />
        <g transform={onTop(SLOT.x0 + 0.4, SLOT.y0, TOP + CARD_T)} stroke="none" className="font-mono">
          <text x={0} y={12.5} fontSize={7} fill="var(--k-muted)">
            queued
            <tspan dx={4} fill="var(--k-fg)">
              then add a test for the + case
            </tspan>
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
