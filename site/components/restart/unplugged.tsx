"use client";

import { animate, AnimatePresence, motion, useMotionValue, useTransform } from "motion/react";
import { useEffect, useRef, useState } from "react";
import { Dashes } from "@/components/ui/frame";
import { Box, Iso, LINE, onTop, p, poly } from "@/components/ui/iso";
import { Keys } from "@/components/ui/keys";
import { useActiveSection } from "@/lib/active-section";
import { useHotkey } from "@/lib/use-hotkey";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";

// Pull the plug on kennel and plug it back in, as a line drawing you can
// grab. kennel's window floats over the floor, corded to a power strip.
// Pull the plug (drag it up, click it, the button, or p while this is the
// section you're reading): the screen folds to a line of light, and the
// window comes apart like an exploded diagram, every tab lifted out of its
// slot with what kennel kept of it written beside it. Push it back in and
// the tabs drop back into place one by one, asleep, then the one you were
// on wakes and resumes its exact session. It plays by itself while on
// screen until you touch it.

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
const AUTO: Record<Power, number> = { on: 3000, off: 3600, boot: 1500, resumed: 3600 };
const BOOT = 1500;

const S = 15;
const WIN = { x0: 0, x1: 14, y0: 0, y1: 8.4, z: 4 };
const TOP = WIN.z + 0.6;
const SIDE = WIN.x0 + 3.4;
const TAB = { x0: WIN.x0 + 0.5, x1: SIDE - 0.4, d: 0.6, h: 0.22 };

// The six tabs as kennel keeps them: name, and the agent's session or the
// shell's folder.
const TABS = [
  { status: "working", name: "fix login 500", kept: "claude 0f4f834e" },
  { status: "running", name: "rate limiter", kept: "codex 7c19a2d0" },
  { status: "running", name: "dev server", kept: "~/Coding/site" },
  { status: "asleep", name: "dark mode", kept: "claude 3b8e51f2" },
  { status: "asleep", name: "release notes", kept: "codex 91d0c7aa" },
  { status: "asleep", name: "dotfiles", kept: "~/.dotfiles" },
] as const;
const tabY = (k: number) => WIN.y0 + 1.7 + k * 1.0;
// How high each tab floats once the window comes apart: fanned, so each
// one hangs clear of the next.
const RISE = (k: number) => 2.2 + (TABS.length - 1 - k) * 0.55;

// The pane's last lines, by length.
const LINES = [5.6, 3.4, 4.2, 3.9, 2.6, 2.0, 5.0];
const PANE_MID = 4.6; // where the screen folds to a line

// The power strip, and the plug in its first socket.
const STRIP = { x0: 6.5, x1: 15, y0: 11.6, y1: 14.4, h: 0.9 };
const PLUG = { x: 9.2, y: 13 };
const OUT = 2.4; // how high the plug rests once pulled
const MAX = 3.6; // how far the cord lets it go
const LETS_GO = 0.8; // pulled past this, the prongs are out

const NOTES = [
  { title: "Every tab comes back", text: "Asleep, with its name, its folder and its session." },
  { title: "The one you were on resumes", text: "Its exact session, by id, right where it was." },
];

const LIT = "color-mix(in oklab, var(--foreground) 12%, transparent)";
const pt = (x: number, y: number, z: number) => p(x, y, z).replace(",", " ");
const xy = (x: number, y: number, z: number) => p(x, y, z).split(",").map(Number) as [number, number];

// The cord hangs from the window's front face to the plug, with some slack
// that pulls tighter as the plug rises. Same commands at every height.
function cord(lift: number) {
  const top = STRIP.h + 1 + lift;
  const sag = Math.max(0.2, 1.4 - lift * 0.35);
  return `M ${pt(PLUG.x, PLUG.y, top)} C ${pt(PLUG.x, PLUG.y, top + 1.2)} ${pt(PLUG.x + 0.6, 10.2, 4.3 - sag)} ${pt(PLUG.x + 0.6, WIN.y1, 4.3)}`;
}

export function Unplugged({ className = "" }: { className?: string }) {
  const [ref, on] = useVisible<SVGSVGElement>();
  const svg = useRef<SVGSVGElement | null>(null);
  const reduce = usePrefersReducedMotion();
  const active = useActiveSection() === "restart";
  const [power, setPower] = useState<Power>("on");
  const [touched, setTouched] = useState(false);
  const [grabbed, setGrabbed] = useState(false);
  const boot = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(boot.current), []);

  const lift = useMotionValue(0);
  const d = useTransform(lift, cord);
  const plugY = useTransform(lift, (l) => -l * S);
  const prongs = useTransform(lift, [0.25, 0.6], [0, 1]);

  const settle = (to: number) => animate(lift, to, { type: "spring", bounce: 0.25, duration: 0.5 });

  const pull = () => {
    clearTimeout(boot.current);
    setPower("off");
  };
  const plugIn = () => {
    clearTimeout(boot.current);
    setPower("boot");
    boot.current = setTimeout(() => setPower("resumed"), BOOT);
  };
  const toggle = () => {
    setTouched(true);
    if (power === "off") {
      settle(0);
      plugIn();
    } else {
      settle(OUT);
      pull();
    }
  };
  useHotkey(active ? "p" : undefined, toggle);

  // By itself, round and round, until someone touches it.
  useEffect(() => {
    if (!on || reduce || touched) return;
    const t = setTimeout(() => {
      if (power === "on" || power === "resumed") {
        settle(OUT);
        pull();
      } else if (power === "off") {
        settle(0);
        plugIn();
      }
    }, AUTO[power]);
    return () => clearTimeout(t);
    // settle, pull and plugIn only touch refs, setters and the motion value.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [on, reduce, touched, power]);

  // Dragging the plug: up pulls it out, as far as the cord reaches; let go
  // low enough and it pushes itself back in.
  const drag = useRef<{ id: number; y0: number; l0: number; k: number; moved: boolean } | null>(null);
  const onDown = (e: React.PointerEvent<SVGGElement>) => {
    const ctm = svg.current?.getScreenCTM();
    if (!ctm) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { id: e.pointerId, y0: e.clientY, l0: lift.get(), k: ctm.d * S, moved: false };
    setGrabbed(true);
    setTouched(true);
  };
  const onMove = (e: React.PointerEvent<SVGGElement>) => {
    const g = drag.current;
    if (!g || g.id !== e.pointerId) return;
    const dy = g.y0 - e.clientY;
    if (Math.abs(dy) > 3) g.moved = true;
    const l = Math.min(MAX, Math.max(0, g.l0 + dy / g.k));
    lift.set(l);
    // The power goes the moment the prongs leave the socket.
    if (l > LETS_GO && power !== "off") pull();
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
    if (lift.get() > LETS_GO) {
      settle(Math.max(OUT, Math.min(MAX, lift.get())));
      if (power !== "off") pull();
    } else {
      settle(0);
      if (power === "off") plugIn();
    }
  };

  const plugged = power !== "off";
  const screen = power === "on" || power === "resumed";
  const apart = power === "off";

  return (
    <div className={`grid lg:grid-cols-[340px_1fr] ${className}`}>
      {/* The way to pull it, what happened, and what comes back. */}
      <div className="relative flex flex-col max-lg:order-2">
        <Dashes vertical className="absolute inset-y-0 right-0 max-lg:hidden" />
        <div className="relative flex flex-col items-start gap-4 px-6 py-6 sm:px-10">
          <Dashes className="absolute inset-x-0 top-0 lg:hidden" />
          <button
            type="button"
            onClick={toggle}
            aria-keyshortcuts="p"
            className="press inline-flex h-10 items-center gap-2.5 rounded-full bg-primary pr-2.5 pl-4 text-[14px] font-medium text-primary-foreground hover:opacity-90"
          >
            {plugged ? "Pull the plug" : "Plug it back in"}
            <span className="hidden sm:inline-flex" aria-hidden>
              <Keys keys="p" tone="porch" />
            </span>
          </button>
          <p className="font-term text-[12.5px] text-ash" aria-live="polite">
            {SAY[power]}
            <span className="text-smoke"> {touched ? "" : "· or drag the plug"}</span>
          </p>
        </div>
        {NOTES.map((n) => (
          <div key={n.title} className="relative flex flex-1 flex-col justify-center px-6 py-5 sm:px-10">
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
          viewBox="-300 -140 500 372"
          label="kennel's window, corded to a power strip. Pull the plug and the window comes apart: every tab lifts out with its session kept beside it. Plug it back in and they drop back into place, and the one you were on resumes its exact session."
          className="h-auto w-full max-w-[540px] touch-none select-none"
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
              resume. The screen folds to a line of light as it goes out, and
              opens from one as it comes back. */}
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
            // The callout: from the tab's left end, out to the left, the name
            // and what kennel kept.
            const [lx, ly] = xy(TAB.x0, y + TAB.d / 2, TOP + TAB.h);
            const end = -128;
            return (
              <motion.g
                key={k}
                initial={false}
                animate={{ y: apart ? -rise * S : 0 }}
                transition={apart ? { type: "spring", bounce: 0.2, duration: 0.8, delay } : { type: "spring", bounce: 0.35, duration: 0.55, delay }}
              >
                {/* The drop line back to its slot. */}
                <polyline
                  points={poly([TAB.x1, y + TAB.d, TOP], [TAB.x1, y + TAB.d, TOP - rise])}
                  stroke={LINE}
                  strokeDasharray="3 3"
                  style={{ opacity: apart ? 1 : 0, transition: `opacity 300ms ease ${apart ? 500 : 0}ms` }}
                />
                <Box from={[TAB.x0, y, TOP]} to={[TAB.x1, y + TAB.d, TOP + TAB.h]} />
                <polygon
                  points={face}
                  stroke={now === "working" || now === "running" ? "var(--foreground)" : LINE}
                  strokeOpacity={now === "running" ? 0.65 : 1}
                  strokeWidth={now === "working" ? 1.5 : 1}
                  fill={now === "working" ? LIT : "none"}
                  style={{ transition: "stroke-opacity 300ms ease" }}
                />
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
                <g style={{ opacity: apart ? 1 : 0, transition: `opacity 300ms ease ${apart ? 600 + k * 40 : 0}ms` }}>
                  <polyline points={`${lx - 4},${ly} ${end},${ly}`} stroke={LINE} />
                  <circle cx={lx - 4} cy={ly} r={1.6} fill="var(--foreground)" stroke="none" />
                  <text x={end - 6} y={ly + 3} textAnchor="end" className="font-mono" fontSize={8.5} stroke="none">
                    <tspan className="fill-chalk">{tab.name}</tspan>
                    <tspan className="fill-smoke"> · {tab.kept}</tspan>
                  </text>
                </g>
              </motion.g>
            );
          })}

          {/* The power strip on the floor, its light, and its sockets. */}
          <Box from={[STRIP.x0, STRIP.y0, 0]} to={[STRIP.x1, STRIP.y1, STRIP.h]} />
          {[PLUG.x - 0.9, PLUG.x + 2.1].map((x) => (
            <polygon
              key={x}
              points={poly([x, PLUG.y - 0.75, STRIP.h], [x + 1.8, PLUG.y - 0.75, STRIP.h], [x + 1.8, PLUG.y + 0.75, STRIP.h], [x, PLUG.y + 0.75, STRIP.h])}
              stroke={LINE}
              fill="var(--background)"
            />
          ))}
          <polygon
            points={poly([STRIP.x1 - 1.3, 12.75, STRIP.h], [STRIP.x1 - 0.7, 12.75, STRIP.h], [STRIP.x1 - 0.7, 13.25, STRIP.h], [STRIP.x1 - 1.3, 13.25, STRIP.h])}
            stroke={plugged ? "var(--foreground)" : LINE}
            fill={plugged ? "var(--foreground)" : "none"}
            style={{ transition: "fill 150ms ease" }}
          />

          {/* The cord, and the plug at its end: grab it. */}
          <motion.path d={d} stroke="var(--foreground)" strokeOpacity={0.55} strokeWidth={1.5} strokeLinecap="round" />
          <motion.g
            style={{ y: plugY, cursor: grabbed ? "grabbing" : "grab" }}
            onPointerDown={onDown}
            onPointerMove={onMove}
            onPointerUp={onUp}
            onPointerCancel={onUp}
          >
            {/* A bigger, invisible handle, for fingers. */}
            <polygon
              points={poly([PLUG.x - 1.6, PLUG.y - 1.4, STRIP.h], [PLUG.x + 1.6, PLUG.y - 1.4, STRIP.h], [PLUG.x + 1.6, PLUG.y + 1.4, STRIP.h + 2.4], [PLUG.x - 1.6, PLUG.y + 1.4, STRIP.h + 2.4])}
              fill="transparent"
              stroke="none"
            />
            {/* The prongs: in the socket, out of sight, until it lifts. */}
            <motion.g stroke="var(--foreground)" strokeWidth={1.5} strokeLinecap="round" style={{ opacity: prongs }}>
              <polyline points={poly([PLUG.x - 0.35, PLUG.y, STRIP.h - 0.55], [PLUG.x - 0.35, PLUG.y, STRIP.h])} />
              <polyline points={poly([PLUG.x + 0.35, PLUG.y, STRIP.h - 0.55], [PLUG.x + 0.35, PLUG.y, STRIP.h])} />
            </motion.g>
            <Box from={[PLUG.x - 0.8, PLUG.y - 0.6, STRIP.h]} to={[PLUG.x + 0.8, PLUG.y + 0.6, STRIP.h + 1]} />
          </motion.g>
        </Iso>
      </div>
    </div>
  );
}
