"use client";

import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { animate, useMotionValue } from "motion/react";
import { ACTIVE, LINES, RESUME, RestartApp, SESSION, TABS, type Pane, type Tab } from "@/components/restart/app";
import { KeyButton } from "@/components/restart/key-button";
import { s } from "@/components/restart/styles";
import { useShown } from "@/components/restart/use-shown";
import { useTimeline } from "@/components/restart/use-timeline";
import { LitMark } from "@/components/ui/frame";
import { useActiveSection } from "@/lib/active-section";
import { useHotkey } from "@/lib/use-hotkey";
import { usePrefersReducedMotion } from "@/lib/use-visible";
import { wall } from "@/lib/wall";

// 03 Restarts: pull the plug on kennel and plug it back in. The window goes
// black when the plug comes out (and the page's wall goes dark with it);
// plugged back in, every tab comes back asleep and the one you were on
// resumes its exact session.
//
// The plug follows your pointer 1:1 from where you grabbed it and resists
// past the cord's reach. Let go under halfway and it springs back in; past
// halfway, or flung away, it stays out. The plug and cord are drawn
// straight to the DOM from two motion values, so dragging never re-renders.

const BACK = 19; // from the plug's centre to where the cord leaves it
const PRONG_END = 24; // from the plug's centre to the tips of the prongs
const INTO = 5; // how far the prongs sit inside the socket
const THROWN = { type: "spring", bounce: 0.2, duration: 0.45 } as const;
const SPRING = { type: "spring", bounce: 0, duration: 0.45 } as const;
const FLING = 0.4; // px per ms

type Point = { x: number; y: number };
type Geo = {
  port: Point; // where the cord leaves the window
  out: Point; // which way it leaves
  home: Point; // the plug's centre when it is in the socket
  reach: number;
  rest: number; // cord length between port and plug at home
  bounds: { x0: number; x1: number; y0: number; y1: number }; // plug offsets allowed
};

type Say = "on" | "off" | "boot" | "resumed";
const SAY: Record<Say, string> = {
  on: "plugged in · 3 awake",
  off: "power off",
  boot: "back on · every tab asleep",
  resumed: `session ${SESSION} · resumed`,
};

const ON_PANE: Pane = { status: "working", word: "working", typed: -1, lines: LINES.length };
const RESUMED: Pane = { ...ON_PANE, typed: RESUME.length };
const ASLEEP: Tab[] = TABS.map((t) => ({ ...t, status: "asleep", mb: 0 }));

export function PlugDemo() {
  const tl = useTimeline();
  const reduce = usePrefersReducedMotion();
  const active = useActiveSection() === "restart";

  const [power, setPower] = useState<"on" | "off">("on");
  const [tabs, setTabs] = useState<Tab[]>(TABS);
  const [pane, setPane] = useState<Pane>(ON_PANE);
  const [say, setSay] = useState<Say>("on");
  const [waking, setWaking] = useState(false);

  const stage = useRef<HTMLDivElement>(null);
  const win = useRef<HTMLDivElement>(null);
  const socket = useRef<HTMLDivElement>(null);
  const plugEl = useRef<HTMLButtonElement>(null);
  const plugArt = useRef<SVGGElement>(null);
  const cord = useRef<SVGPathElement>(null);
  const hint = useRef<HTMLDivElement>(null);
  const pilot = useRef<SVGCircleElement>(null);

  const geo = useRef<Geo | null>(null);
  const plugged = useRef(true);
  const booting = useRef(false);
  const drag = useRef<{
    id: number;
    sx: number;
    sy: number;
    x0: number;
    y0: number;
    moved: boolean;
    trail: { t: number; x: number; y: number }[];
  } | null>(null);
  const swallowClick = useRef(false);

  const x = useMotionValue(0);
  const y = useMotionValue(0);

  // ---------- drawing ----------

  const draw = useCallback(() => {
    const g = geo.current;
    if (!g || !plugEl.current || !cord.current || !plugArt.current) return;
    const ox = x.get();
    const oy = y.get();
    const cx = g.home.x + ox;
    const cy = g.home.y + oy;
    const d = Math.hypot(ox, oy);

    // The plug turns to face away from the cord as it leaves the socket,
    // and sits level when it is in.
    const toHome = Math.atan2(g.home.y - g.port.y, g.home.x - g.port.x);
    let turn = Math.atan2(cy - g.port.y, cx - g.port.x) - toHome;
    if (turn > Math.PI) turn -= 2 * Math.PI;
    if (turn < -Math.PI) turn += 2 * Math.PI;
    const deg = Math.max(-30, Math.min(30, (turn * 180) / Math.PI)) * Math.min(1, d / (g.reach * 0.6));
    const a = (deg * Math.PI) / 180;

    plugEl.current.style.transform = `translate3d(${cx}px, ${cy}px, 0)`;
    plugArt.current.style.transform = `rotate(${deg}deg)`;

    // The cord: leaves the window level, hangs with its slack, and meets
    // the back of the plug in line with it. The tighter it is pulled, the
    // straighter it gets.
    const bx = cx - BACK * Math.cos(a);
    const by = cy - BACK * Math.sin(a);
    const span = Math.hypot(bx - g.port.x, by - g.port.y);
    const sag = Math.max(4, Math.min(64, (g.rest + g.reach - span) * 0.38));
    const k = Math.max(18, Math.min(84, span * 0.42));
    const c1x = g.port.x + g.out.x * k;
    const c1y = g.port.y + g.out.y * k + sag * 0.8;
    const c2x = bx - Math.cos(a) * k;
    const c2y = by - Math.sin(a) * k + sag;
    cord.current.setAttribute(
      "d",
      `M ${g.port.x.toFixed(1)} ${g.port.y.toFixed(1)} C ${c1x.toFixed(1)} ${c1y.toFixed(1)}, ${c2x.toFixed(1)} ${c2y.toFixed(1)}, ${bx.toFixed(1)} ${by.toFixed(1)}`,
    );

    // While it is still in, pulling it dims the window and the socket's
    // light a little: the power is going.
    if (plugged.current) {
      const going = Math.min(1, d / (g.reach / 2));
      if (hint.current) hint.current.style.opacity = String(going * 0.32);
      if (pilot.current) pilot.current.style.opacity = String(1 - going * 0.7);
    }
  }, [x, y]);

  useLayoutEffect(() => {
    const measure = () => {
      const st = stage.current?.getBoundingClientRect();
      const w = win.current?.getBoundingClientRect();
      const k = socket.current?.getBoundingClientRect();
      if (!st || !w || !k) return;
      const below = k.top - st.top > w.bottom - st.top;
      const home = { x: k.left - st.left + INTO - PRONG_END, y: k.top - st.top + k.height / 2 };
      const port = below
        ? { x: w.left - st.left + w.width * 0.36, y: w.bottom - st.top }
        : { x: w.right - st.left, y: w.top - st.top + w.height - 62 };
      const reach = below ? 128 : 150;
      geo.current = {
        port,
        out: below ? { x: 0, y: 1 } : { x: 1, y: 0 },
        home,
        reach,
        rest: Math.hypot(home.x - BACK - port.x, home.y - port.y),
        bounds: {
          x0: 26 - home.x,
          x1: st.width - 26 - home.x,
          y0: (below ? w.bottom - st.top + 26 : 24) - home.y,
          y1: st.height - 22 - home.y,
        },
      };
      // A resize while the plug is out keeps it inside the drawing.
      if (!plugged.current) {
        x.set(clamp(x.get(), geo.current.bounds.x0, geo.current.bounds.x1));
        y.set(clamp(y.get(), geo.current.bounds.y0, geo.current.bounds.y1));
      }
      draw();
      if (plugEl.current) plugEl.current.style.visibility = "visible";
    };
    measure();
    const ro = new ResizeObserver(measure);
    if (stage.current) ro.observe(stage.current);
    return () => ro.disconnect();
  }, [draw, x, y]);

  useEffect(() => {
    const a = x.on("change", draw);
    const b = y.on("change", draw);
    return () => {
      a();
      b();
    };
  }, [x, y, draw]);

  // ---------- power ----------

  // The end of the boot, all at once: used when the demo leaves the
  // screen mid-boot, so nothing waits on a timer out of sight.
  const settle = useCallback(() => {
    tl.clear();
    booting.current = false;
    setWaking(false);
    setPower("on");
    setTabs(ASLEEP.map((t, i) => (i === ACTIVE ? { ...TABS[ACTIVE] } : t)));
    setPane(RESUMED);
    setSay("resumed");
  }, [tl]);

  const unplug = useCallback(() => {
    if (!plugged.current) return;
    plugged.current = false;
    booting.current = false;
    tl.clear();
    setWaking(false);
    setPower("off");
    setSay("off");
    if (pilot.current) pilot.current.style.opacity = "";
    wall({ type: "sleep" });
  }, [tl]);

  const plugIn = useCallback(
    (delay = 0) => {
      if (plugged.current) return;
      plugged.current = true;
      booting.current = true;
      tl.clear();
      // Under the black glass, so dropping it shows nothing.
      if (hint.current) hint.current.style.opacity = "0";
      tl.at(delay, () => {
        // Power: the window fades up with every tab asleep...
        setPower("on");
        setWaking(true);
        setTabs(ASLEEP);
        setPane({ status: "asleep", word: "asleep", typed: -1, lines: 0 });
        setSay("boot");
        if (reduce) {
          tl.at(700, settle);
          return;
        }
        // ...then the tab you were on wakes and resumes its session.
        const t0 = 560;
        tl.at(t0, () => {
          setTabs(ASLEEP.map((t, i) => (i === ACTIVE ? { ...t, status: "working", mb: 64 } : t)));
          setPane({ status: "working", word: "starting", typed: 0, lines: 0 });
        });
        for (let i = 1; i <= RESUME.length; i++) {
          tl.at(t0 + 120 + i * 12, () => setPane((p) => ({ ...p, typed: i })));
        }
        const t1 = t0 + 120 + RESUME.length * 12 + 160;
        tl.at(t1, () => {
          setPane((p) => ({ ...p, word: "working" }));
          setTabs(ASLEEP.map((t, i) => (i === ACTIVE ? { ...TABS[ACTIVE] } : t)));
        });
        LINES.forEach((_, i) => tl.at(t1 + 80 + i * 55, () => setPane((p) => ({ ...p, lines: i + 1 }))));
        tl.at(t1 + 80 + LINES.length * 55 + 120, () => {
          booting.current = false;
          setSay("resumed");
        });
      });
    },
    [tl, reduce, settle],
  );

  const [ref, shown] = useShown<HTMLDivElement>((on) => {
    if (!on && booting.current) settle();
  });

  // ---------- moving the plug ----------

  const springTo = (tx: number, ty: number, vx = 0, vy = 0, thrown = false) => {
    if (reduce) {
      x.set(tx);
      y.set(ty);
      const el = plugEl.current;
      if (el) {
        el.classList.remove(s.swap);
        void el.offsetWidth;
        el.classList.add(s.swap);
      }
      return;
    }
    const opts = thrown ? THROWN : SPRING;
    animate(x, tx, { ...opts, velocity: vx * 1000 });
    animate(y, ty, { ...opts, velocity: vy * 1000 });
  };

  // Where an unplugged plug comes to rest: where it was let go, carried a
  // little further by its speed, kept within the cord's reach and the
  // drawing.
  const restAt = (px: number, py: number) => {
    const g = geo.current!;
    const r = Math.hypot(px, py);
    const max = g.reach * 0.96;
    if (r > max) {
      px = (px / r) * max;
      py = (py / r) * max;
    }
    return { x: clamp(px, g.bounds.x0, g.bounds.x1), y: clamp(py, g.bounds.y0, g.bounds.y1) };
  };

  const toggle = useCallback(() => {
    const g = geo.current;
    if (!g) return;
    if (plugged.current) {
      unplug();
      // Out of the wall and hanging a little below it.
      const out = restAt(g.out.y ? -g.reach * 0.5 : -g.reach * 0.16, g.out.y ? g.reach * 0.12 : g.reach * 0.5);
      springTo(out.x, out.y);
    } else {
      springTo(0, 0);
      plugIn(reduce ? 0 : 200);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [unplug, plugIn, reduce]);

  useHotkey(active ? "p" : undefined, toggle);

  const onPointerDown = (e: React.PointerEvent<HTMLButtonElement>) => {
    // Reduced motion keeps the drag; only the release changes (it lands
    // with a short fade instead of a spring, see springTo).
    if (drag.current || !geo.current) return;
    if (e.pointerType === "mouse" && e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    x.stop();
    y.stop();
    const t = performance.now();
    drag.current = {
      id: e.pointerId,
      sx: e.clientX,
      sy: e.clientY,
      x0: x.get(),
      y0: y.get(),
      moved: false,
      trail: [{ t, x: x.get(), y: y.get() }],
    };
  };

  const onPointerMove = (e: React.PointerEvent<HTMLButtonElement>) => {
    const d = drag.current;
    const g = geo.current;
    if (!d || !g || e.pointerId !== d.id) return;
    let px = d.x0 + e.clientX - d.sx;
    let py = d.y0 + e.clientY - d.sy;
    if (!d.moved && Math.hypot(px - d.x0, py - d.y0) < 3) return;
    d.moved = true;
    // Past the cord's reach it gives, less and less.
    const r = Math.hypot(px, py);
    if (r > g.reach) {
      const rr = g.reach + rubber(r - g.reach, 90);
      px = (px / r) * rr;
      py = (py / r) * rr;
    }
    px = soft(px, g.bounds.x0, g.bounds.x1);
    py = soft(py, g.bounds.y0, g.bounds.y1);
    x.set(px);
    y.set(py);
    const t = performance.now();
    d.trail.push({ t, x: px, y: py });
    while (d.trail.length > 2 && t - d.trail[0].t > 100) d.trail.shift();
  };

  const onPointerUp = (e: React.PointerEvent<HTMLButtonElement>) => {
    const d = drag.current;
    const g = geo.current;
    if (!d || !g || e.pointerId !== d.id) return;
    drag.current = null;
    if (!d.moved) return; // a tap: the click handler toggles
    swallowClick.current = true;

    const t = performance.now();
    const recent = d.trail.filter((p) => t - p.t < 90);
    const first = recent[0];
    const last = d.trail[d.trail.length - 1];
    const dt = first && last ? last.t - first.t : 0;
    const vx = dt > 8 ? (last.x - first.x) / dt : 0;
    const vy = dt > 8 ? (last.y - first.y) / dt : 0;
    const speed = Math.hypot(vx, vy);
    const px = x.get();
    const py = y.get();
    const dist = Math.hypot(px, py);
    const away = px * vx + py * vy > 0;

    if (plugged.current) {
      if (dist > g.reach / 2 || (speed > FLING && away)) {
        unplug();
        const to = restAt(px + vx * 90, py + vy * 90);
        springTo(to.x, to.y, vx, vy, true);
      } else {
        springTo(0, 0, vx, vy, true);
      }
    } else if (dist < g.reach * 0.38 || (speed > FLING && !away && dist < g.reach)) {
      springTo(0, 0, vx, vy, true);
      plugIn(140);
    } else {
      const to = restAt(px + vx * 90, py + vy * 90);
      springTo(to.x, to.y, vx, vy, true);
    }
  };

  const onClick = () => {
    if (swallowClick.current) {
      swallowClick.current = false;
      return;
    }
    toggle();
  };

  const off = power === "off";
  return (
    <div ref={ref} data-live={shown ? "on" : "off"}>
      <div className={s.box}>
        <div ref={stage} className={`${s.stage} select-none`}>
          <div ref={win} className={s.window}>
            <div className="window relative overflow-hidden text-app-fg">
              <RestartApp tabs={tabs} pane={pane} waking={waking} />
              <div ref={hint} aria-hidden className={s.glass} style={{ opacity: 0 }} />
              <div aria-hidden data-on={off} className={`${s.glass} ${s.dark}`} />
            </div>
          </div>

          <svg aria-hidden className={s.cord}>
            <path ref={cord} fill="none" stroke="rgb(237 236 231 / 0.3)" strokeWidth={1.5} strokeLinecap="round" />
          </svg>

          <button
            ref={plugEl}
            type="button"
            className={s.plug}
            style={{ visibility: "hidden" }}
            aria-label={off ? "plug it back in" : "pull the plug"}
            onPointerDown={onPointerDown}
            onPointerMove={onPointerMove}
            onPointerUp={onPointerUp}
            onPointerCancel={onPointerUp}
            onClick={onClick}
          >
            <svg viewBox="-24 -22 48 44" width={48} height={44} aria-hidden>
              <g ref={plugArt}>
                <path d="M15 -5h9M15 5h9" stroke="rgb(237 236 231 / 0.5)" strokeWidth={2} strokeLinecap="round" />
                <rect x={-19} y={-4} width={5} height={8} rx={1.5} fill="var(--pane)" stroke="rgb(237 236 231 / 0.3)" strokeWidth={1.5} />
                <rect x={-14.25} y={-11.25} width={29.5} height={22.5} rx={6.5} strokeWidth={1.5} className={s.plugBody} />
                <path d="M-6 -4.5v9M-1.5 -4.5v9M3 -4.5v9" stroke="rgb(237 236 231 / 0.13)" strokeWidth={1.5} strokeLinecap="round" />
              </g>
            </svg>
          </button>

          {/* The socket: a pane on the wall, with its two slots and a small
              lamplight that shows the power is on. */}
          <div ref={socket} aria-hidden className={s.socket}>
            <svg width={36} height={48} viewBox="0 0 36 48" className="block overflow-visible">
              <rect x={0.75} y={0.75} width={34.5} height={46.5} rx={7.5} fill="var(--graphite)" stroke="rgb(237 236 231 / 0.25)" strokeWidth={1.5} />
              <path d="M5 19h8M5 29h8" stroke="rgb(237 236 231 / 0.32)" strokeWidth={2} strokeLinecap="round" />
              <circle ref={pilot} data-on={!off} cx={26} cy={9} r={2} fill="var(--lamp)" className={s.pilot} />
            </svg>
          </div>
        </div>
      </div>

      <p className="t-label mt-4 flex h-5 items-center gap-2.5" aria-live="polite">
        <LitMark lit={say === "on" || say === "resumed"} />
        <span key={say} className={`${s.say} ${say === "off" ? "text-smoke" : "text-ash"}`}>
          {SAY[say]}
        </span>
      </p>

      <div className="mt-6 flex flex-wrap items-center gap-x-4 gap-y-3">
        <KeyButton labels={["pull the plug", "plug it back in"]} showing={off ? 1 : 0} keys="p" onClick={toggle} />
        <span className="t-small text-smoke">or drag the plug out of the wall, and back</span>
      </div>
    </div>
  );
}

function clamp(v: number, lo: number, hi: number) {
  return Math.max(lo, Math.min(hi, v));
}

// How far something follows when pulled `over` past where it should stop:
// less and less, never more than `dim`.
function rubber(over: number, dim: number) {
  const c = 0.55;
  return (over * dim * c) / (dim + c * over);
}

// Inside [lo, hi] it follows exactly; outside it, it gives.
function soft(v: number, lo: number, hi: number) {
  if (v < lo) return lo - rubber(lo - v, 60);
  if (v > hi) return hi + rubber(v - hi, 60);
  return v;
}
