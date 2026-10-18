"use client";

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { animate, motion, useMotionValue, useTransform } from "motion/react";
import { AgentGlyph, StatusMark, type Agent, type Status } from "./marks";

type Tab = { name: string; agent: Agent; status: Status; mb: number; session?: string };

const TABS: Tab[] = [
  { name: "fix login 500", agent: "claude", status: "working", mb: 312, session: "4b1e9a07" },
  { name: "hero copy", agent: "claude", status: "waiting", mb: 288, session: "c7d2f8e1" },
  { name: "rate limiter", agent: "codex", status: "running", mb: 268, session: "019a3c2e" },
  { name: "dark mode", agent: "claude", status: "asleep", mb: 0, session: "9e8d7c6b" },
  { name: "release notes", agent: "codex", status: "asleep", mb: 0, session: "019a40b7" },
  { name: "dotfiles", agent: "shell", status: "asleep", mb: 0 },
];
const ACTIVE = 1;

const PLUG_W = 58;
const PLUG_H = 30;
// How far the plug moves before it has left the socket, and how close it
// has to come back to go in again.
const OUT = 22;
const IN = 64;

type Power = "on" | "off" | "booting";

export function PlugDemo() {
  const area = useRef<HTMLDivElement>(null);
  const screen = useRef<HTMLDivElement>(null);
  const socket = useRef<HTMLDivElement>(null);
  const [geo, setGeo] = useState({ port: { x: 0, y: 0 }, home: { x: 0, y: 0 }, ready: false });
  const geoRef = useRef(geo);
  const [power, setPower] = useState<Power>("on");
  const [tabs, setTabs] = useState(TABS);
  const plugged = useRef(true);
  const timers = useRef<number[]>([]);
  const x = useMotionValue(0);
  const y = useMotionValue(0);
  // Bumped on every measure, so the cable redraws for a new layout too.
  const measured = useMotionValue(0);

  useLayoutEffect(() => {
    const measure = () => {
      const a = area.current?.getBoundingClientRect();
      const s = screen.current?.getBoundingClientRect();
      const k = socket.current?.getBoundingClientRect();
      if (!a || !s || !k) return;
      const next = {
        port: { x: s.right - a.left, y: s.top - a.top + s.height * 0.7 },
        home: { x: k.left - a.left - PLUG_W / 2 + 6, y: k.top - a.top + k.height / 2 },
        ready: true,
      };
      geoRef.current = next;
      setGeo(next);
      measured.set(measured.get() + 1);
    };
    measure();
    const ro = new ResizeObserver(measure);
    if (area.current) ro.observe(area.current);
    return () => ro.disconnect();
  }, [measured]);

  useEffect(() => () => timers.current.forEach(clearTimeout), []);
  const later = (ms: number, fn: () => void) => timers.current.push(window.setTimeout(fn, ms));

  // The cable hangs from the window to the back of the plug, sagging more
  // the further apart they are.
  const cable = useTransform(() => {
    measured.get();
    const { port, home } = geoRef.current;
    const ex = home.x + x.get() - PLUG_W / 2;
    const ey = home.y + y.get();
    const dist = Math.hypot(ex - port.x, ey - port.y);
    // Both ends leave level, then the slack drops between them.
    const reach = Math.min(90, 24 + dist * 0.3);
    const sag = 26 + dist * 0.32;
    return `M ${port.x} ${port.y} C ${port.x + reach} ${port.y + sag}, ${ex - reach} ${ey + sag}, ${ex} ${ey}`;
  });

  const unplug = () => {
    if (!plugged.current) return;
    plugged.current = false;
    timers.current.forEach(clearTimeout);
    setPower("off");
  };

  const plugIn = () => {
    if (plugged.current) return;
    plugged.current = true;
    timers.current.forEach(clearTimeout);
    // Everything comes back asleep, then the tab you were on wakes into
    // the same session.
    setTabs(TABS.map((t) => ({ ...t, status: "asleep" as Status, mb: 0 })));
    later(160, () => setPower("booting"));
    later(1300, () =>
      setTabs((ts) => ts.map((t, i) => (i === ACTIVE ? { ...t, status: "working", mb: 64 } : t))),
    );
    later(2300, () => {
      setTabs((ts) => ts.map((t, i) => (i === ACTIVE ? { ...TABS[ACTIVE] } : t)));
      setPower("on");
    });
  };

  const home = () => {
    animate(x, 0, { type: "spring", duration: 0.45, bounce: 0.25 });
    animate(y, 0, { type: "spring", duration: 0.45, bounce: 0.25 });
  };

  // Let go close enough to the socket, or glide there, and it goes in.
  const settle = () => {
    if (Math.hypot(x.get(), y.get()) < IN) {
      home();
      plugIn();
    }
  };

  const toggle = () => {
    if (plugged.current) {
      unplug();
      animate(x, -110, { type: "spring", duration: 0.5, bounce: 0.2 });
      animate(y, 46, { type: "spring", duration: 0.5, bounce: 0.2 });
    } else {
      home();
      plugIn();
    }
  };

  const off = power === "off";
  const awake = tabs.filter((t) => t.status !== "asleep");
  const memory = awake.reduce((n, t) => n + t.mb, 0);

  return (
    <div>
      <div ref={area} className="relative h-[380px] touch-none select-none">
        {/* The wall and its socket */}
        <div className="absolute top-0 right-0 bottom-0 w-3 rounded-l-sm bg-line" aria-hidden />
        <div
          ref={socket}
          className="absolute top-1/2 right-3 flex h-[64px] w-[38px] -translate-y-1/2 flex-col items-center justify-center gap-2 rounded-l-xl bg-raised shadow-[0_0_0_1px_var(--color-line-strong)]"
          aria-hidden
        >
          <span className="h-3 w-1.5 rounded-full bg-page" />
          <span className="h-3 w-1.5 rounded-full bg-page" />
        </div>

        {/* The window */}
        <div
          ref={screen}
          className="absolute top-1/2 left-0 w-[min(300px,62%)] -translate-y-1/2 overflow-hidden rounded-[14px] bg-base surface"
        >
          <div className="flex h-9 items-center gap-2 border-b border-line px-3.5">
            <span className="text-[12.5px] font-semibold">kennel</span>
            <span className="ml-auto font-mono text-[11px] tabular-nums text-subtle">
              {off ? "–" : `${awake.length}/${tabs.length}`}
            </span>
          </div>
          <div className="relative h-[262px] bg-[color-mix(in_oklab,var(--color-base)_55%,black)]">
            <div
              className="absolute inset-0 bg-base p-1.5 transition-[transform,opacity,filter] ease-(--ease-in-out)"
              style={{
                transform: off ? "scale(0.9, 0.006)" : "none",
                opacity: off ? 0 : 1,
                filter: off ? "brightness(2.5)" : "none",
                transitionDuration: off ? "260ms" : "380ms",
              }}
            >
              {tabs.map((t, i) => (
                <div
                  key={`${t.name}-${power === "booting" ? "b" : "s"}`}
                  className={`flex h-9 items-center gap-2.5 rounded-lg px-2.5 ${
                    i === ACTIVE ? "bg-raised" : ""
                  } ${power === "booting" ? "rise" : ""}`}
                  style={power === "booting" ? { animationDelay: `${120 + i * 70}ms`, animationDuration: "420ms" } : undefined}
                >
                  <StatusMark status={t.status} />
                  <span className={`flex-1 truncate text-[12.5px] ${t.status === "asleep" ? "text-subtle" : "text-fg"}`}>
                    {t.name}
                  </span>
                  <AgentGlyph agent={t.agent} className="text-subtle" />
                </div>
              ))}
              <div className="mx-2.5 mt-2 border-t border-line pt-2 font-mono text-[10.5px] text-subtle">
                {power === "booting" && tabs[ACTIVE].status === "working" ? (
                  <span className="line-in block text-accent">
                    claude --resume {TABS[ACTIVE].session}…
                  </span>
                ) : power === "booting" ? (
                  <span className="block">every tab is back, asleep</span>
                ) : (
                  <span className="block tabular-nums">
                    {awake.length} awake · {memory} MB
                  </span>
                )}
              </div>
            </div>
            <p
              className="absolute inset-0 flex items-center justify-center text-[12px] text-subtle transition-opacity duration-300"
              style={{ opacity: off ? 1 : 0, transitionDelay: off ? "300ms" : "0ms" }}
              aria-live="polite"
            >
              {off ? "no power" : ""}
            </p>
          </div>
        </div>

        {/* The cable and the plug */}
        {geo.ready && (
          <svg className="pointer-events-none absolute inset-0 size-full overflow-visible" aria-hidden>
            <motion.path
              d={cable}
              fill="none"
              stroke="var(--color-line-strong)"
              strokeWidth={9}
              strokeLinecap="round"
            />
            <motion.path d={cable} fill="none" stroke="var(--color-muted)" strokeWidth={5} strokeLinecap="round" />
          </svg>
        )}
        {geo.ready && (
          <motion.div
            drag
            dragConstraints={area}
            dragElastic={0.18}
            dragTransition={{ power: 0.22, timeConstant: 220 }}
            onDrag={() => Math.hypot(x.get(), y.get()) > OUT && unplug()}
            onDragEnd={settle}
            onDragTransitionEnd={settle}
            className="absolute cursor-grab active:cursor-grabbing"
            style={{
              x,
              y,
              left: geo.home.x - PLUG_W / 2,
              top: geo.home.y - PLUG_H / 2,
              width: PLUG_W,
              height: PLUG_H,
            }}
            aria-hidden
          >
            {/* prongs, then the body */}
            <span className="absolute top-[7px] -right-[9px] h-1.5 w-3 rounded-r-sm bg-subtle" />
            <span className="absolute bottom-[7px] -right-[9px] h-1.5 w-3 rounded-r-sm bg-subtle" />
            <span className="absolute inset-0 rounded-[9px] bg-raised shadow-[0_0_0_1px_var(--color-line-strong),0_6px_14px_-6px_rgb(0_0_0/0.5)]">
              <span className="absolute top-1/2 left-2.5 flex -translate-y-1/2 flex-col gap-[3px]">
                <span className="h-[2px] w-4 rounded-full bg-line-strong" />
                <span className="h-[2px] w-4 rounded-full bg-line-strong" />
                <span className="h-[2px] w-4 rounded-full bg-line-strong" />
              </span>
              <span
                className="absolute top-1/2 right-2.5 size-1.5 -translate-y-1/2 rounded-full transition-colors duration-200"
                style={{ background: off ? "var(--color-line-strong)" : "var(--color-ok)" }}
              />
            </span>
          </motion.div>
        )}
      </div>
      <div className="mt-4 flex items-center gap-3 text-[13px] text-subtle">
        <button
          type="button"
          onClick={toggle}
          className="press h-8 rounded-lg bg-raised px-3 text-fg shadow-[0_0_0_1px_var(--color-line-strong)] hover:bg-raised-hover"
        >
          {off ? "plug it back in" : "pull the plug"}
        </button>
        <span>or drag the plug out of the wall, and back.</span>
      </div>
    </div>
  );
}
