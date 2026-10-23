"use client";

import { animate, AnimatePresence, motion, useMotionValue, useTransform, type MotionValue } from "motion/react";
import { useEffect, useRef, useState } from "react";
import { Dashes } from "@/components/ui/frame";
import { Box, Frustum, Iso, LINE, onTop, p, poly } from "@/components/ui/iso";
import { Keys } from "@/components/ui/keys";
import { useActiveSection } from "@/lib/active-section";
import { useHotkey } from "@/lib/use-hotkey";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";

// Pull the plug on kennel and plug it back in, as a line drawing you play
// with. kennel's window floats over the floor, corded to a power strip with
// two sockets. Pick the plug up and carry it anywhere on the floor, the
// cord following: out of its socket, the screen folds to a line of light
// and the window comes apart like an exploded diagram, every tab lifted out
// of its slot. Drop the plug
// on either socket and it snaps in: the tabs fall back into place one by
// one, asleep, then the one you were on wakes and resumes its exact
// session. p does the same while this is the section you're reading. It
// plays by itself while on screen until you touch it.

type Power = "on" | "off" | "boot" | "resumed";

const SAY: Record<Power, React.ReactNode> = {
  on: "plugged in · 3 awake",
  off: "power off · every tab kept",
  boot: "back on · every tab asleep",
  resumed: (
    <>
      session <span className="text-chalk">0f4f834e</span> · resumed
    </>
  ),
};
// How long each state holds when it plays by itself.
const AUTO: Record<Power, number> = { on: 2800, off: 3600, boot: 1500, resumed: 3400 };
const BOOT = 1500;

const S = 15;
const WIN = { x0: 0, x1: 14, y0: 0, y1: 8.4, z: 4 };
const TOP = WIN.z + 0.6;
const SIDE = WIN.x0 + 3.4;
const TAB = { x0: WIN.x0 + 0.5, x1: SIDE - 0.4, d: 0.6, h: 0.22 };

// The six tabs: the one you were on, two others awake, three asleep.
const TABS = [
  { status: "working" },
  { status: "running" },
  { status: "running" },
  { status: "asleep" },
  { status: "asleep" },
  { status: "asleep" },
] as const;
const tabY = (k: number) => WIN.y0 + 1.7 + k * 1.0;
// How high each tab floats once the window comes apart: fanned, so each
// one hangs clear of the next.
const RISE = (k: number) => 1.5 + (TABS.length - 1 - k) * 0.5;

// The pane's last lines, by length.
const LINES = [5.6, 3.4, 4.2, 3.9, 2.6, 2.0, 5.0];
const PANE_MID = 4.6; // where the screen folds to a line

// The power strip and its two sockets.
const STRIP = { x0: 5, x1: 17.6, y0: 11.2, y1: 15.2, h: 1 };
const SOCKETS = [8.7, 13.4].map((x) => ({ x, y: 13.2 }));
// The plug and its sockets are drawn in their own units around their
// middles, then scaled up, so the plug reads as one at this size.
const K = 1.6;
// The plug: standing in a socket its body sits on the strip; anywhere else
// it stands on its prongs.
const BLADE = 0.42; // blade length, in the plug's own units
const PRONG = BLADE * K;
const HANG = 1.3; // off a socket it hangs this far above whatever is under it
const HOVER = 1.6; // how high it rides while carried
const SNAP = 1.8; // dropped this close to a socket, it goes in
// Where it may go: in front of the window, as far as the cord reaches.
const ANCHOR = { x: 10, y: WIN.y1 };
const REACH = 8.5;
const AREA = { x0: -1.5, x1: 18, y0: 10.2, y1: 18 };
// Where it rests when it pulls itself out.
const REST = { x: 3.4, y: 16.4 };

const LIT = "color-mix(in oklab, var(--foreground) 12%, transparent)";
const pt = (x: number, y: number, z: number) => p(x, y, z).replace(",", " ");
const xy = (x: number, y: number, z: number) => p(x, y, z).split(",").map(Number) as [number, number];
const onStrip = (x: number, y: number) => x > STRIP.x0 && x < STRIP.x1 && y > STRIP.y0 && y < STRIP.y1;
const floorAt = (x: number, y: number) => (onStrip(x, y) ? STRIP.h : 0) + PRONG + HANG;

const NOTES = [
  { title: "Every tab comes back", text: "Asleep, with its name, its folder and its session." },
  { title: "The one you were on resumes", text: "Its exact session, by id, right where it was." },
];

// The cord: from the top of the plug's neck, rising a little, then over to
// where it leaves the window's front face, slack when the plug is near.
function cord(x: number, y: number, z: number) {
  const top = z + 1.75 * K;
  const far = Math.hypot(x - ANCHOR.x, y - ANCHOR.y) / REACH;
  const sag = 1.6 * (1 - far);
  return `M ${pt(x, y, top)} C ${pt(x, y, top + 1.3)} ${pt(ANCHOR.x, ANCHOR.y + 1.8, 4.3 - sag)} ${pt(ANCHOR.x, ANCHOR.y, 4.3)}`;
}

export function Unplugged({ className = "" }: { className?: string }) {
  const [ref, on] = useVisible<SVGSVGElement>();
  const svg = useRef<SVGSVGElement | null>(null);
  const reduce = usePrefersReducedMotion();
  const active = useActiveSection() === "restart";
  const [power, setPower] = useState<Power>("on");
  const [seated, setSeated] = useState(true);
  const [touched, setTouched] = useState(false);
  const [grabbed, setGrabbed] = useState(false);
  const boot = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(boot.current), []);

  const px = useMotionValue(SOCKETS[0].x);
  const py = useMotionValue(SOCKETS[0].y);
  const pz = useMotionValue(STRIP.h);
  const d = useTransform([px, py, pz] as MotionValue<number>[], ([x, y, z]: number[]) => cord(x, y, z));
  const atX = useTransform([px, py] as MotionValue<number>[], ([x, y]: number[]) => (x - y) * 0.866 * S);
  const atY = useTransform([px, py, pz] as MotionValue<number>[], ([x, y, z]: number[]) => (x + y) * 0.5 * S - z * S);
  // Its shadow on whatever is under it, so you can see where it will land.
  const shadowY = useTransform([px, py] as MotionValue<number>[], ([x, y]: number[]) => (x + y) * 0.5 * S - (floorAt(x, y) - PRONG - HANG) * S);
  const shadowOn = useTransform(pz, (z) => Math.min(1, Math.max(0, (z - STRIP.h - 0.05) / 0.5)) * 0.7);

  const spring = { type: "spring", bounce: 0.2, duration: 0.5 } as const;

  const pull = () => {
    clearTimeout(boot.current);
    setSeated(false);
    setPower("off");
  };
  const plugIn = () => {
    clearTimeout(boot.current);
    setSeated(true);
    setPower("boot");
    boot.current = setTimeout(() => setPower("resumed"), BOOT);
  };

  // Carried to a spot: up, across, down.
  const carry = async (x: number, y: number, z: number) => {
    await animate(pz, Math.max(pz.get(), floorAt(px.get(), py.get())) + HOVER, { duration: 0.25, ease: "easeOut" });
    await Promise.all([animate(px, x, spring), animate(py, y, spring)]);
    await animate(pz, z, { type: "spring", bounce: 0.3, duration: 0.4 });
  };
  const pullOut = () => {
    pull();
    carry(REST.x, REST.y, floorAt(REST.x, REST.y));
  };
  const pushIn = async (s = SOCKETS[0]) => {
    await carry(s.x, s.y, STRIP.h);
    plugIn();
  };
  const toggle = () => {
    setTouched(true);
    if (power === "off") pushIn();
    else pullOut();
  };
  useHotkey(active ? "p" : undefined, toggle);

  // By itself, round and round, until someone touches it.
  useEffect(() => {
    if (!on || reduce || touched) return;
    const t = setTimeout(() => {
      if (power === "on" || power === "resumed") pullOut();
      else if (power === "off") pushIn();
    }, AUTO[power]);
    return () => clearTimeout(t);
    // pullOut and pushIn only touch refs, setters and motion values.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [on, reduce, touched, power]);

  // Carrying the plug: picked up, it rides over the floor under the pointer,
  // as far as the cord reaches; dropped near a socket it goes in.
  const drag = useRef<{ id: number; cx: number; cy: number; x0: number; y0: number; kx: number; ky: number; moved: boolean } | null>(null);
  const onDown = (e: React.PointerEvent<SVGGElement>) => {
    const ctm = svg.current?.getScreenCTM();
    if (!ctm) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { id: e.pointerId, cx: e.clientX, cy: e.clientY, x0: px.get(), y0: py.get(), kx: ctm.a, ky: ctm.d, moved: false };
    setGrabbed(true);
    setTouched(true);
  };
  const onMove = (e: React.PointerEvent<SVGGElement>) => {
    const g = drag.current;
    if (!g || g.id !== e.pointerId) return;
    const dsx = (e.clientX - g.cx) / g.kx;
    const dsy = (e.clientY - g.cy) / g.ky;
    if (!g.moved && Math.hypot(dsx, dsy) < 4) return;
    if (!g.moved) {
      g.moved = true;
      if (seated) pull();
      animate(pz, floorAt(px.get(), py.get()) + HOVER, { duration: 0.18, ease: "easeOut" });
    }
    // Screen to floor, at the height it rides at.
    const u = dsx / (0.866 * S);
    const v = dsy / (0.5 * S);
    let x = Math.min(AREA.x1, Math.max(AREA.x0, g.x0 + (u + v) / 2));
    let y = Math.min(AREA.y1, Math.max(AREA.y0, g.y0 + (v - u) / 2));
    const r = Math.hypot(x - ANCHOR.x, y - ANCHOR.y);
    if (r > REACH) {
      x = ANCHOR.x + ((x - ANCHOR.x) * REACH) / r;
      y = ANCHOR.y + ((y - ANCHOR.y) * REACH) / r;
    }
    px.set(x);
    py.set(y);
  };
  const onUp = (e: React.PointerEvent<SVGGElement>) => {
    const g = drag.current;
    if (!g || g.id !== e.pointerId) return;
    drag.current = null;
    setGrabbed(false);
    if (!g.moved) {
      toggle();
      return;
    }
    const x = px.get();
    const y = py.get();
    const near = SOCKETS.find((s) => Math.hypot(s.x - x, s.y - y) < SNAP);
    if (near) {
      Promise.all([animate(px, near.x, { duration: 0.15 }), animate(py, near.y, { duration: 0.15 })]).then(() =>
        animate(pz, STRIP.h, { duration: 0.12, ease: [0.55, 0, 1, 0.45] }).then(plugIn),
      );
    } else {
      animate(pz, floorAt(x, y), { type: "spring", bounce: 0.35, duration: 0.45 });
    }
  };

  const plugged = power !== "off";
  const screen = power === "on" || power === "resumed";
  const apart = power === "off";

  return (
    <div className={`grid lg:grid-cols-[340px_1fr] ${className}`}>
      {/* What happened, how to do it, and what comes back. */}
      <div className="relative flex flex-col max-lg:order-2">
        <Dashes vertical className="absolute inset-y-0 right-0 max-lg:hidden" />
        <div className="relative flex flex-col gap-2 px-6 py-6 sm:px-10">
          <Dashes className="absolute inset-x-0 top-0 lg:hidden" />
          <p className="font-term text-[13px] text-chalk" aria-live="polite">
            {SAY[power]}
          </p>
          <p className="t-small">
            Carry the plug, or press <Keys keys="p" />.
          </p>
        </div>
        {NOTES.map((n) => (
          <div key={n.title} className="relative flex flex-1 flex-col justify-center px-6 py-4 sm:px-10">
            <Dashes className="absolute inset-x-0 top-0" />
            <h3 className="t-title text-[16px] text-chalk">{n.title}</h3>
            <p className="t-small mt-1.5">{n.text}</p>
          </div>
        ))}
      </div>
      <div className="flex items-center justify-center px-3 py-8 sm:px-8">
        <Iso
          svgRef={(el) => {
            svg.current = el;
            ref.current = el;
          }}
          viewBox="-195 -126 390 378"
          label="kennel's window, corded to a power strip. Carry the plug off its socket and the window comes apart: every tab lifts out of its slot. Put it back on a socket and they drop back into place, and the one you were on resumes its exact session."
          className="h-auto w-full max-w-[480px] touch-none select-none"
        >
          {/* Where the window stands. */}
          <g stroke={LINE} strokeDasharray="4 4" strokeOpacity={0.7}>
            <polygon points={poly([WIN.x0, WIN.y0, 0], [WIN.x1, WIN.y0, 0], [WIN.x1, WIN.y1, 0], [WIN.x0, WIN.y1, 0])} />
            <polyline points={poly([WIN.x0, WIN.y1, WIN.z], [WIN.x0, WIN.y1, 0])} />
            <polyline points={poly([WIN.x1, WIN.y1, WIN.z], [WIN.x1, WIN.y1, 0])} />
            <polyline points={poly([WIN.x1, WIN.y0, WIN.z], [WIN.x1, WIN.y0, 0])} />
          </g>

          {/* The window. */}
          <Box from={[WIN.x0, WIN.y0, WIN.z]} to={[WIN.x1, WIN.y1, TOP]} />
          <g stroke={LINE}>
            <polyline points={poly([WIN.x0 + 0.3, WIN.y0 + 1.2, TOP], [WIN.x1 - 0.3, WIN.y0 + 1.2, TOP])} />
            <polyline points={poly([SIDE, WIN.y0 + 1.2, TOP], [SIDE, WIN.y1 - 0.3, TOP])} />
          </g>
          <text transform={onTop(WIN.x0 + 0.5, WIN.y0 + 0.92, TOP)} className="fill-ash font-mono" fontSize={7.5} stroke="none">
            kennel
          </text>
          <text
            transform={onTop(SIDE + 0.5, WIN.y0 + 0.92, TOP)}
            className="fill-chalk font-mono"
            fontSize={7.5}
            stroke="none"
            style={{ opacity: screen ? 1 : 0, transition: "opacity 300ms ease" }}
          >
            {power === "resumed" ? "claude --resume 0f4f834e" : "fix login 500"}
          </text>

          {/* The pane: its last lines, gone with the power, typed back on
              resume. The screen folds to a line of light as it goes out,
              and opens from one as it comes back. */}
          <g key={power === "resumed" ? "resumed" : "steady"} stroke="var(--foreground)" strokeLinecap="round" strokeWidth={1.5}>
            {LINES.map((len, j) => (
              <motion.polyline
                key={j}
                points={poly([SIDE + 0.6, 2.2 + j * 0.8, TOP], [SIDE + 0.6 + len, 2.2 + j * 0.8, TOP])}
                strokeOpacity={j === LINES.length - 1 ? 0.9 : 0.45}
                initial={power === "resumed" && !reduce ? { pathLength: 0 } : false}
                animate={{ pathLength: 1, opacity: screen ? 1 : 0 }}
                transition={{
                  pathLength: { duration: 0.3, delay: 0.25 + j * 0.16, ease: "easeOut" },
                  opacity: { duration: 0.15 },
                }}
              />
            ))}
          </g>
          <AnimatePresence>
            {(power === "off" || power === "boot") && !reduce && (
              <motion.polyline
                key={power}
                points={poly([SIDE + 0.4, PANE_MID, TOP], [WIN.x1 - 0.5, PANE_MID, TOP])}
                stroke="var(--foreground)"
                strokeWidth={2}
                strokeLinecap="round"
                initial={{ opacity: 1, pathLength: power === "off" ? 1 : 0.02 }}
                animate={{ opacity: 0, pathLength: power === "off" ? 0.02 : 1 }}
                transition={{ duration: 0.55, ease: [0.4, 0, 0.2, 1] }}
              />
            )}
          </AnimatePresence>

          {/* The tabs' empty slots, seen while they are out. */}
          {TABS.map((_, k) => (
            <polygon
              key={k}
              points={poly([TAB.x0, tabY(k), TOP], [TAB.x1, tabY(k), TOP], [TAB.x1, tabY(k) + TAB.d, TOP], [TAB.x0, tabY(k) + TAB.d, TOP])}
              stroke={LINE}
              strokeDasharray="2 2"
            />
          ))}

          {/* The tabs. Back to front, so nearer ones cover farther ones. */}
          {TABS.map((tab, k) => {
            const y = tabY(k);
            const now = !plugged ? tab.status : power === "boot" ? "asleep" : power === "resumed" ? (k === 0 ? "working" : "asleep") : tab.status;
            const rise = RISE(k);
            // Out in order front to back, back in order back to front.
            const delay = apart ? 0.25 + (TABS.length - 1 - k) * 0.07 : 0.05 + k * 0.1;
            const face = poly([TAB.x0, y, TOP + TAB.h], [TAB.x1, y, TOP + TAB.h], [TAB.x1, y + TAB.d, TOP + TAB.h], [TAB.x0, y + TAB.d, TOP + TAB.h]);
            return (
              <motion.g
                key={k}
                initial={false}
                animate={{ y: apart ? -rise * S : 0 }}
                transition={apart ? { type: "spring", bounce: 0.2, duration: 0.8, delay } : { type: "spring", bounce: 0.35, duration: 0.55, delay }}
              >
                {/* Hovered while out, a tab lifts a little more. */}
                <g className={`group/tab ${apart ? "pointer-events-auto" : "pointer-events-none"}`}>
                  {/* The drop line back to its slot. */}
                  <polyline
                    points={poly([TAB.x1, y + TAB.d, TOP], [TAB.x1, y + TAB.d, TOP - rise])}
                    stroke={LINE}
                    strokeDasharray="3 3"
                    style={{ opacity: apart ? 1 : 0, transition: `opacity 300ms ease ${apart ? 500 : 0}ms` }}
                  />
                  <g className="transition-transform duration-300 ease-(--ease-wake) group-hover/tab:-translate-y-1">
                    <Box from={[TAB.x0, y, TOP]} to={[TAB.x1, y + TAB.d, TOP + TAB.h]} />
                    <polygon
                      points={face}
                      stroke={now === "working" || now === "running" ? "var(--foreground)" : LINE}
                      strokeOpacity={now === "running" ? 0.65 : 1}
                      strokeWidth={now === "working" ? 1.5 : 1}
                      fill={now === "working" ? LIT : "none"}
                      className="transition-[fill] group-hover/tab:fill-[color-mix(in_oklab,var(--foreground)_14%,transparent)]"
                    />
                  </g>
                  {k === 0 && power === "resumed" && !reduce && (
                    <motion.polygon
                      points={face}
                      stroke="var(--foreground)"
                      initial={{ opacity: 0.9, scale: 1 }}
                      animate={{ opacity: 0, scale: 1.4 }}
                      transition={{ duration: 0.9, ease: "easeOut", delay: 0.2 }}
                      style={{ transformBox: "fill-box", transformOrigin: "center" }}
                    />
                  )}
                </g>
              </motion.g>
            );
          })}

          {/* The power strip on the floor, its light, and two sockets: two
              slots and a ground hole each. */}
          <Box from={[STRIP.x0, STRIP.y0, 0]} to={[STRIP.x1, STRIP.y1, STRIP.h]} />
          {SOCKETS.map((s) => {
            const [sx, sy] = xy(s.x, s.y, STRIP.h);
            return (
              <g key={s.x} transform={`translate(${sx} ${sy}) scale(${K})`}>
                <polygon
                  points={poly([-1.05, -0.85, 0], [1.05, -0.85, 0], [1.05, 0.85, 0], [-1.05, 0.85, 0])}
                  stroke={LINE}
                  strokeWidth={1 / K}
                  fill="color-mix(in oklab, var(--foreground) 4%, var(--background))"
                />
                <g stroke="var(--foreground)" strokeOpacity={0.6} strokeWidth={1.5 / K} strokeLinecap="round">
                  <polyline points={poly([-0.32, -0.18, 0], [-0.32, 0.18, 0])} />
                  <polyline points={poly([0.32, -0.18, 0], [0.32, 0.18, 0])} />
                </g>
                <polygon
                  points={poly([-0.09, 0.42, 0], [0.09, 0.42, 0], [0.09, 0.6, 0], [-0.09, 0.6, 0])}
                  fill="var(--foreground)"
                  fillOpacity={0.6}
                  stroke="none"
                />
              </g>
            );
          })}
          <polygon
            points={poly([STRIP.x1 - 1.5, 12.9, STRIP.h], [STRIP.x1 - 0.8, 12.9, STRIP.h], [STRIP.x1 - 0.8, 13.5, STRIP.h], [STRIP.x1 - 1.5, 13.5, STRIP.h])}
            stroke={plugged ? "var(--foreground)" : LINE}
            fill={plugged ? "var(--foreground)" : "none"}
            style={{ transition: "fill 150ms ease" }}
          />

          {/* Where the plug will land, while it's carried. */}
          <motion.g style={{ x: atX, y: shadowY, opacity: shadowOn }} pointerEvents="none">
            <polygon
              points={poly([-0.75 * K, -0.55 * K, 0], [0.75 * K, -0.55 * K, 0], [0.75 * K, 0.55 * K, 0], [-0.75 * K, 0.55 * K, 0])}
              stroke="var(--foreground)"
              strokeOpacity={0.5}
              strokeDasharray="2 2"
            />
          </motion.g>

          {/* The cord, and the plug at its end: pick it up. */}
          <motion.path d={d} stroke="var(--foreground)" strokeOpacity={0.6} strokeWidth={1.6} strokeLinecap="round" pointerEvents="none" />
          <motion.g
            style={{ x: atX, y: atY, cursor: grabbed ? "grabbing" : "grab" }}
            onPointerDown={onDown}
            onPointerMove={onMove}
            onPointerUp={onUp}
            onPointerCancel={onUp}
            className="group/plug"
          >
            {/* A bigger, invisible handle, for fingers. */}
            <polygon
              points={poly([-1.6 * K, -1.4 * K, -0.8 * K], [1.6 * K, -1.4 * K, -0.8 * K], [1.6 * K, 1.4 * K, 2.4 * K], [-1.6 * K, 1.4 * K, 2.4 * K])}
              fill="transparent"
              stroke="none"
            />
            <g className="transition-transform duration-200 ease-(--ease-ui) group-hover/plug:-translate-y-1">
              {/* Hanging from its cord, it sways a little. */}
              <motion.g
                animate={!seated && !grabbed && !reduce ? { y: [0, -2.5, 0] } : { y: 0 }}
                transition={!seated && !grabbed ? { duration: 2.4, ease: "easeInOut", repeat: Infinity } : { duration: 0.2 }}
              >
                <g transform={`scale(${K})`} strokeWidth={1 / K}>
                  <Plug seated={seated} />
                </g>
              </motion.g>
            </g>
          </motion.g>
          {!touched && !reduce && (
            <g pointerEvents="none" className="motion-safe:animate-pulse">
              <text transform={onTop(SOCKETS[0].x - 1.6, STRIP.y1 + 1.3, 0)} className="fill-ash font-mono" fontSize={10} stroke="none">
                pick me up
              </text>
            </g>
          )}
        </Iso>
      </div>
    </div>
  );
}

// A wall plug, drawn around the middle of its base: a body that tapers to
// a slim strain relief where the cord comes out of the top, and two flat
// blades under it. Seated, the blades are in the socket, out of sight.
function Plug({ seated }: { seated: boolean }) {
  return (
    <g>
      {!seated && (
        <g>
          <Box from={[-0.36, -0.17, -BLADE]} to={[-0.3, 0.17, 0]} />
          <Box from={[0.3, -0.17, -BLADE]} to={[0.36, 0.17, 0]} />
        </g>
      )}
      <Frustum base={[1.5, 1.1]} top={[1.05, 0.78]} z={[0, 1.05]} />
      {/* The grip: one groove around the body. */}
      <g stroke={LINE} strokeLinecap="round">
        <polyline points={poly([-0.68, 0.5, 0.42], [0.68, 0.5, 0.42], [0.68, -0.5, 0.42])} />
      </g>
      <Frustum base={[0.5, 0.5]} top={[0.28, 0.28]} z={[1.05, 1.75]} />
    </g>
  );
}
