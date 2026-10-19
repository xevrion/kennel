"use client";

import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { animate, useMotionValue, useSpring } from "motion/react";
import { ACTIVE, LINES, RESUME, RestartApp, SESSION, TABS, type Pane, type Tab } from "@/components/restart/app";
import { PlugArt, SocketArt } from "@/components/restart/art";
import { KeyButton } from "@/components/restart/key-button";
import { s } from "@/components/restart/styles";
import { useShown } from "@/components/restart/use-shown";
import { useTimeline } from "@/components/restart/use-timeline";
import { Callout } from "@/components/ui/callout";
import { LitMark } from "@/components/ui/frame";
import { useActiveSection } from "@/lib/active-section";
import { lookedAt, useFirstLook } from "@/lib/use-first-look";
import { useHotkey } from "@/lib/use-hotkey";
import { usePrefersReducedMotion } from "@/lib/use-visible";
import { centerOf, wall } from "@/lib/wall";

// 03 Restarts: pull the plug on kennel and plug it back in. The screen
// folds to a line of light and goes out when the plug leaves the wall (and
// the page's wall goes dark with it); plugged back in, it opens out again,
// every tab comes back asleep and the one you were on resumes its exact
// session.
//
// The plug behaves like one. While its prongs are in the socket it barely
// moves sideways and pulls out stiffly, then lets go all at once. Out of
// the wall it follows your pointer 1:1 from where you grabbed it, as far as
// the cord reaches. Bring it near the socket lined up and it pushes itself
// in with a click. The cord hangs from the window with weight and swings a
// little as the plug moves, then settles. Everything is drawn straight to
// the DOM from motion values, so dragging never re-renders.

const BACK = 36.5; // body centre to where the cord leaves the plug (art.tsx)
const LIP = 24.5; // body centre to the plug's face
const PRONG = 14; // how far the prongs go in: pull it this far and it is out
const GRIP = 0.55; // while they are in, the plug moves this much per px pulled
const SOCKET_MID = 40; // from the socket's top to its slots' centre
const SPRING = { type: "spring", bounce: 0, duration: 0.4 } as const;
const THROWN = { type: "spring", bounce: 0.2, duration: 0.45 } as const;
const SEAT = { type: "spring", bounce: 0, duration: 0.24 } as const;
const LINE_UP = { type: "spring", bounce: 0, duration: 0.32 } as const;
// The last push in: it gathers speed and stops dead against the socket.
const PUSH = { duration: 0.09, ease: [0.55, 0, 1, 0.45] } as const;
const FLING = 0.4; // px per ms
// The cord's belly and the plug's tilt: a little under-damped, so they
// swing once or twice and settle (about 0.8 s), like a real cable.
const SWAY = { stiffness: 140, damping: 12.5, mass: 1 };
const TURN = { stiffness: 260, damping: 20, mass: 1 };

type Point = { x: number; y: number };
type Geo = {
  port: Point; // where the cord leaves the window's bottom edge
  home: Point; // the plug's centre when it is in the socket
  len: number; // how far the cord reaches from the port
  bounds: { x0: number; x1: number; y0: number; y1: number }; // plug offsets allowed
};

type Drag = {
  id: number;
  // "in": the prongs are in the socket. "free": out of the wall.
  // "seating": pushing itself in; the pointer waits.
  mode: "in" | "free" | "seating";
  sx: number;
  sy: number;
  ax: number; // the offset the pointer's movement is added to
  ay: number;
  dx: number;
  dy: number;
  catchX: number; // what is left of the jump when the plug lets go
  catchY: number;
  catching?: { stop: () => void };
  armed: boolean; // may seat itself (not until it has left the socket's reach)
  reanchor: boolean;
  moved: boolean;
  trail: { t: number; x: number; y: number }[];
};

type Say = "on" | "off" | "boot" | "resumed";
const SAY: Record<Say, React.ReactNode> = {
  on: "plugged in · 3 awake",
  off: "power off",
  boot: "back on · every tab asleep",
  resumed: (
    <>
      session <span className="text-chalk">{SESSION}</span> · resumed
    </>
  ),
};

const ON_PANE: Pane = { status: "working", word: "working", typed: -1, lines: LINES.length };
const RESUMED: Pane = { ...ON_PANE, typed: RESUME.length };
const ASLEEP: Tab[] = TABS.map((t) => ({ ...t, status: "asleep", mb: 0 }));

export function PlugDemo() {
  const tl = useTimeline();
  const reduce = usePrefersReducedMotion();
  const active = useActiveSection() === "restart";

  const [power, setPower] = useState<"on" | "off" | "boot">("on");
  const [led, setLed] = useState(true);
  const [tabs, setTabs] = useState<Tab[]>(TABS);
  const [pane, setPane] = useState<Pane>(ON_PANE);
  const [say, setSay] = useState<Say>("on");
  const [waking, setWaking] = useState(false);

  const stage = useRef<HTMLDivElement>(null);
  const win = useRef<HTMLDivElement>(null);
  const socket = useRef<HTMLDivElement>(null);
  const plugEl = useRef<HTMLButtonElement>(null);
  const plugArt = useRef<SVGGElement>(null);
  const ledEl = useRef<SVGGElement>(null);
  const flashEl = useRef<SVGRectElement>(null);
  const cordOuter = useRef<SVGPathElement>(null);
  const cordCore = useRef<SVGPathElement>(null);
  const cordSheen = useRef<SVGPathElement>(null);
  const grommet = useRef<SVGRectElement>(null);
  const dim = useRef<HTMLDivElement>(null);
  const note = useRef<HTMLSpanElement>(null);

  // "drag me" by the plug until the demo is first touched (drag, button or
  // key); then it goes, and so does the first-look tug if it hasn't run.
  const [fresh, setFresh] = useState(true);
  const touched = useCallback(() => {
    lookedAt("plug");
    setFresh(false);
  }, []);

  const geo = useRef<Geo | null>(null);
  const plugged = useRef(true);
  const booting = useRef(false);
  const drag = useRef<Drag | null>(null);
  const swallowClick = useRef(false);

  // The plug's offset from home, its tilt, and the cord's belly.
  const x = useMotionValue(0);
  const y = useMotionValue(0);
  const turnTo = useMotionValue(0);
  const turn = useSpring(turnTo, TURN);
  const bellyToX = useMotionValue(0);
  const bellyToY = useMotionValue(0);
  const bellyX = useSpring(bellyToX, SWAY);
  const bellyY = useSpring(bellyToY, SWAY);

  // ---------- drawing ----------

  const cordEnd = useCallback(
    (g: Geo, deg: number) => {
      const a = (deg * Math.PI) / 180;
      const cx = g.home.x + x.get();
      const cy = g.home.y + y.get();
      return { x: cx - BACK * Math.cos(a), y: cy - BACK * Math.sin(a), a };
    },
    [x, y],
  );

  // The cord: drops out of the window, hangs through its belly (a spring,
  // so it lags and swings as the plug moves) and meets the back of the plug
  // in line with it. Drawn three times: a ring, the core, a thin sheen.
  const drawCord = useCallback(() => {
    const g = geo.current;
    if (!g || !cordOuter.current || !cordCore.current || !cordSheen.current) return;
    const p0 = { x: g.port.x, y: g.port.y + 6 };
    const p3 = cordEnd(g, turn.get());
    const bx = bellyX.get();
    const by = bellyY.get();
    const span = Math.hypot(p3.x - p0.x, p3.y - p0.y);
    // One curve, so it can't kink: it leaves the window straight down and
    // the plug straight out of its back, and the belly (where it hangs,
    // swinging on its spring) pulls both handles with it, mostly the one at
    // the window, so the cord still meets the plug nearly in line.
    // Handles scale with the span, so a short cord bends instead of curling.
    const kA = clamp(span * 0.32, 8, 64);
    const kB = clamp(span * 0.28, 6, 56);
    const ox = bx - (p0.x + p3.x) / 2;
    const oy = by - (p0.y + p3.y) / 2;
    const c1 = { x: p0.x + ox * 1.75, y: p0.y + kA + oy * 1.75 };
    const c2 = { x: p3.x - Math.cos(p3.a) * kB + ox * 0.25, y: p3.y - Math.sin(p3.a) * kB + oy * 0.25 };
    const d = `M${f(p0.x)} ${f(p0.y)}C${f(c1.x)} ${f(c1.y)} ${f(c2.x)} ${f(c2.y)} ${f(p3.x)} ${f(p3.y)}`;
    cordOuter.current.setAttribute("d", d);
    cordCore.current.setAttribute("d", d);
    cordSheen.current.setAttribute("d", d);
  }, [cordEnd, turn, bellyX, bellyY]);

  // Where the belly wants to hang for the plug where it is now: under the
  // middle of the cord, lower the more slack there is.
  const bellyFor = useCallback(
    (g: Geo, deg: number) => {
      const p0 = { x: g.port.x, y: g.port.y + 6 };
      const p3 = cordEnd(g, deg);
      const span = Math.hypot(p3.x - p0.x, p3.y - p0.y) || 1;
      // Slack hangs as a belly between two points side by side, and
      // straight down between two points one above the other.
      const level = Math.abs(p3.x - p0.x) / span;
      const sag = clamp((g.len - span) * 0.42, 3, 60) * (0.3 + 0.7 * level);
      // Never much lower than the lower end: the plug hangs on the cord,
      // so the cord doesn't dip under it and climb back up.
      return { x: (p0.x + p3.x) / 2, y: Math.min((p0.y + p3.y) / 2 + sag, Math.max(p0.y, p3.y) + 6) };
    },
    [cordEnd],
  );

  const placePlug = useCallback(() => {
    const g = geo.current;
    if (!g || !plugEl.current) return;
    const ox = x.get();
    const oy = y.get();
    const cx = g.home.x + ox;
    const cy = g.home.y + oy;
    plugEl.current.style.transform = `translate3d(${cx}px, ${cy}px, 0)`;

    // In the wall it sits level. Out of it, the cord pulls its back
    // towards the window, so it turns to point away from where the cord
    // comes from: under the window it hangs nose down, its back in line
    // with the cord. Near the socket it eases back to level.
    let deg = 0;
    if (!plugged.current) {
      const t = (Math.atan2(cy - g.port.y, cx - g.port.x) * 180) / Math.PI;
      // Exactly level at home, so it seats square.
      deg = clamp(t, -40, 160) * Math.min(1, Math.hypot(ox, oy) / 84);
    }
    turnTo.set(deg);
    const b = bellyFor(g, deg);
    bellyToX.set(b.x);
    bellyToY.set(b.y);
    if (reduce) {
      turn.jump(deg);
      bellyX.jump(b.x);
      bellyY.jump(b.y);
    }
    drawCord();

    // Pulling it while the prongs are still in: the picture dims and the
    // power light fades, the power is going.
    if (plugged.current) {
      const going = clamp(-ox / PRONG, 0, 1);
      if (dim.current) dim.current.style.opacity = String(going * 0.5);
      if (ledEl.current) ledEl.current.style.opacity = going > 0 ? String(1 - going * 0.75) : "";
    }
  }, [x, y, turnTo, turn, bellyFor, bellyToX, bellyToY, bellyX, bellyY, drawCord, reduce]);

  useLayoutEffect(() => {
    const measure = () => {
      const st = stage.current?.getBoundingClientRect();
      const w = win.current?.getBoundingClientRect();
      const k = socket.current?.getBoundingClientRect();
      if (!st || !w || !k) return;
      const home = { x: k.left - st.left + 0.5 - LIP, y: k.top - st.top + SOCKET_MID };
      // On a phone the cord leaves further right, so it hangs clear of the
      // status line's longest words ("back on · every tab asleep").
      const port = { x: Math.round(w.left - st.left + w.width * (w.width < 480 ? 0.7 : 0.58)), y: w.bottom - st.top };
      const span = Math.hypot(home.x - BACK - port.x, home.y - port.y - 6);
      const g: Geo = {
        port,
        home,
        len: span * 1.1 + 48,
        bounds: {
          x0: 46 - home.x,
          x1: -PRONG - 2,
          y0: w.bottom - st.top + 24 - home.y,
          y1: st.height - 24 - home.y,
        },
      };
      geo.current = g;
      grommet.current?.setAttribute("x", String(port.x - 8));
      grommet.current?.setAttribute("y", String(port.y - 1));
      // The note's arrow ends just under the plug's body, at home.
      if (note.current) {
        note.current.style.left = `${Math.round(home.x - 14)}px`;
        note.current.style.top = `${Math.round(home.y + 27)}px`;
      }
      // A resize while the plug is out keeps it inside the drawing.
      if (!plugged.current && !drag.current) {
        const to = restIn(g, x.get(), y.get());
        x.jump(to.x);
        y.jump(to.y);
      }
      placePlug();
      turn.jump(turnTo.get());
      const b = bellyFor(g, turnTo.get());
      bellyX.jump(b.x);
      bellyY.jump(b.y);
      if (plugArt.current) plugArt.current.style.transform = `rotate(${turnTo.get()}deg)`;
      drawCord();
      if (plugEl.current) plugEl.current.style.visibility = "visible";
    };
    measure();
    const ro = new ResizeObserver(measure);
    if (stage.current) ro.observe(stage.current);
    return () => ro.disconnect();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [placePlug, drawCord, bellyFor]);

  useEffect(() => {
    const offs = [
      x.on("change", placePlug),
      y.on("change", placePlug),
      turn.on("change", (v) => {
        if (plugArt.current) plugArt.current.style.transform = `rotate(${v}deg)`;
        drawCord();
      }),
      bellyX.on("change", drawCord),
      bellyY.on("change", drawCord),
    ];
    return () => offs.forEach((off) => off());
  }, [x, y, turn, bellyX, bellyY, placePlug, drawCord]);

  // ---------- feedback ----------

  // The socket (and the plug, when it seats) give a little: +1 into the
  // wall, -1 out of it.
  // On a phone the click is felt too, where the device can: one short tick
  // as the prongs seat or leave, on the same frame as the knock. Only when
  // finger is on the plug, so the button and the p key stay silent.
  const touchy = useRef(false);
  const knock = (dir: 1 | -1, withPlug: boolean) => {
    if (touchy.current) navigator.vibrate?.(8);
    if (reduce) return;
    const els = [socket.current, withPlug ? (plugEl.current?.firstElementChild as HTMLElement | null) : null];
    for (const el of els) {
      if (!el) continue;
      el.style.setProperty("--knock", `${dir * 1.5}px`);
      el.classList.remove(s.knock);
      void el.getBoundingClientRect();
      el.classList.add(s.knock);
    }
  };

  const flash = () => {
    const el = flashEl.current;
    if (!el) return;
    el.classList.remove(s.flashOn);
    void el.getBoundingClientRect();
    el.classList.add(s.flashOn);
  };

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
    setLed(false);
    setSay("off");
    if (ledEl.current) ledEl.current.style.opacity = "";
    if (dim.current) dim.current.style.opacity = "0";
    wall({ type: "sleep" });
  }, [tl]);

  const plugIn = useCallback(
    (delay = 0) => {
      if (plugged.current) return;
      plugged.current = true;
      booting.current = true;
      tl.clear();
      setLed(true);
      if (ledEl.current) ledEl.current.style.opacity = "";
      tl.at(delay, () => {
        // Power: the screen opens out with every tab asleep...
        setPower("boot");
        setWaking(true);
        setTabs(ASLEEP);
        setPane({ status: "asleep", word: "asleep", typed: -1, lines: 0 });
        setSay("boot");
        if (win.current) wall({ type: "burst", ...centerOf(win.current), count: 10 });
        if (reduce) {
          tl.at(700, settle);
          return;
        }
        // ...then the tab you were on wakes and resumes its session.
        const t0 = 760;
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

  // The first time the demo is well in view, the plug tugs once against
  // its socket, the way a cable does when someone brushes it: out 6px (the
  // picture dims a touch, the power light wavers), back home with its
  // click. Then nothing moves until you do.
  useFirstLook(ref, "plug", () => {
    if (!plugged.current || drag.current || !geo.current) return;
    animate(x, -6, {
      duration: 0.14,
      ease: [0.23, 1, 0.32, 1],
      onComplete: () => {
        if (drag.current || !plugged.current) return;
        animate(x, 0, { ...SEAT, onComplete: () => knock(1, true) });
      },
    });
  });

  // ---------- moving the plug ----------

  const restAt = (px: number, py: number) => restIn(geo.current!, px, py);

  const fadeSwap = () => {
    const el = plugEl.current;
    if (!el) return;
    el.classList.remove(s.swap);
    void el.getBoundingClientRect();
    el.classList.add(s.swap);
  };

  // The prongs go in and it clicks: power.
  const seat = () => {
    if (plugged.current) return;
    knock(1, true);
    flash();
    plugIn(reduce ? 0 : 120);
    const d = drag.current;
    if (d) {
      d.mode = "in";
      d.reanchor = true;
    }
  };

  // Line the prongs up with the slots, then push it home.
  const seatFrom = (vx = 0, vy = 0) => {
    if (reduce) {
      x.jump(0);
      y.jump(0);
      fadeSwap();
      seat();
      return;
    }
    const pre = -PRONG - 1;
    let pushed = false;
    const push = () => {
      if (pushed) return;
      pushed = true;
      animate(y, 0, { duration: 0.09 });
      animate(x, 0, { ...PUSH, onComplete: seat });
    };
    const near = () => {
      if (Math.abs(x.get() - pre) < 1.5 && Math.abs(y.get()) < 1.5) push();
    };
    animate(x, pre, { ...LINE_UP, velocity: vx * 1000, onUpdate: near, onComplete: push });
    animate(y, 0, { ...LINE_UP, velocity: vy * 1000, onUpdate: near });
  };

  const pullOut = () => {
    unplug();
    knock(-1, false);
    const to = restAt(-74, 26);
    if (reduce) {
      x.jump(to.x);
      y.jump(to.y);
      fadeSwap();
      return;
    }
    // It comes out straight (a little speed along the socket's axis) and
    // then drops to hang.
    animate(x, to.x, { ...SPRING, velocity: -420 });
    animate(y, to.y, SPRING);
  };

  const toggle = () => {
    if (!geo.current || drag.current) return;
    if (plugged.current) pullOut();
    else seatFrom();
  };
  const toggleRef = useRef(toggle);
  useEffect(() => {
    toggleRef.current = toggle;
  });
  const onToggle = useCallback(() => {
    touchy.current = false;
    touched();
    toggleRef.current();
  }, [touched]);
  useHotkey(active ? "p" : undefined, onToggle);

  const moveFree = (d: Drag) => {
    const g = geo.current!;
    const p = reachOf(g, d.ax + d.dx + d.catchX, d.ay + d.dy + d.catchY, true);
    const px = soft(p.x, g.bounds.x0, g.bounds.x1);
    const py = soft(p.y, g.bounds.y0, g.bounds.y1);
    x.set(px);
    y.set(py);
    // Near the socket and lined up: it pushes itself in.
    if (!d.armed) d.armed = px < -PRONG - 16 || Math.abs(py) > 12;
    else if (px > -PRONG - 12 && Math.abs(py) < 9) {
      d.catching?.stop();
      d.mode = "seating";
      seatFrom();
    }
  };

  const onPointerDown = (e: React.PointerEvent<HTMLButtonElement>) => {
    if (drag.current || !geo.current) return;
    if (e.pointerType === "mouse" && e.button !== 0) return;
    touchy.current = e.pointerType === "touch";
    touched();
    e.currentTarget.setPointerCapture(e.pointerId);
    e.currentTarget.dataset.held = "true";
    x.stop();
    y.stop();
    const inWall = plugged.current;
    if (inWall) {
      // It may be sliding home after a pull; it is in, so it sits in.
      x.jump(Math.min(0, x.get()));
    }
    drag.current = {
      id: e.pointerId,
      mode: inWall ? "in" : "free",
      sx: e.clientX,
      sy: e.clientY,
      ax: x.get(),
      ay: y.get(),
      dx: 0,
      dy: 0,
      catchX: 0,
      catchY: 0,
      armed: !inWall && x.get() < -PRONG - 16,
      reanchor: false,
      moved: false,
      trail: [{ t: performance.now(), x: x.get(), y: y.get() }],
    };
  };

  const onPointerMove = (e: React.PointerEvent<HTMLButtonElement>) => {
    const d = drag.current;
    if (!d || !geo.current || e.pointerId !== d.id) return;
    if (d.reanchor) {
      d.reanchor = false;
      d.sx = e.clientX;
      d.sy = e.clientY;
    }
    const dx = e.clientX - d.sx;
    const dy = e.clientY - d.sy;
    if (!d.moved && Math.hypot(dx, dy) < 3) return;
    d.moved = true;
    d.dx = dx;
    d.dy = dy;

    if (d.mode === "in") {
      const pull = -dx * GRIP;
      if (pull > PRONG) {
        // Out: it lets go all at once and catches up with the pointer.
        unplug();
        knock(-1, false);
        d.mode = "free";
        d.armed = false;
        d.ax = 0;
        d.ay = 0;
        const cx = x.get() - dx;
        const cy = y.get() - dy;
        d.catchX = cx;
        d.catchY = cy;
        d.catching = animate(1, 0, {
          duration: reduce ? 0 : 0.26,
          ease: [0.23, 1, 0.32, 1],
          onUpdate: (k) => {
            d.catchX = cx * k;
            d.catchY = cy * k;
            if (drag.current === d && d.mode === "free") moveFree(d);
          },
        });
        moveFree(d);
      } else {
        // Held by the socket: stiff along it, nearly locked across it.
        x.set(pull >= 0 ? -pull : rubber(-pull, 1.5));
        y.set(Math.sign(dy) * rubber(Math.abs(dy), 3));
      }
    } else if (d.mode === "free") {
      moveFree(d);
    }

    const t = performance.now();
    d.trail.push({ t, x: x.get(), y: y.get() });
    while (d.trail.length > 2 && t - d.trail[0].t > 100) d.trail.shift();
  };

  const onPointerUp = (e: React.PointerEvent<HTMLButtonElement>) => {
    const d = drag.current;
    const g = geo.current;
    if (!d || !g || e.pointerId !== d.id) return;
    drag.current = null;
    e.currentTarget.dataset.held = "false";
    d.catching?.stop();
    if (!d.moved) return; // a tap: the click handler toggles
    swallowClick.current = true;
    if (d.mode === "seating") return;

    if (d.mode === "in") {
      // Let go half out: it slides back home with a small click.
      const was = -x.get();
      if (reduce) {
        x.jump(0);
        y.jump(0);
      } else {
        animate(x, 0, { ...SEAT, onComplete: () => was > 2 && knock(1, true) });
        animate(y, 0, SEAT);
      }
      return;
    }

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
    const toward = vx > 0.05;
    const near = px > -84 && Math.abs(py) < 30;
    const thrownIn = toward && speed > FLING && Math.abs(py) < 40;

    if ((near && (speed < FLING || toward)) || thrownIn) {
      seatFrom(vx, vy);
      return;
    }
    const to = restAt(px + vx * 90, py + vy * 90);
    if (reduce) {
      x.jump(to.x);
      y.jump(to.y);
      return;
    }
    animate(x, to.x, { ...THROWN, velocity: vx * 1000 });
    animate(y, to.y, { ...THROWN, velocity: vy * 1000 });
  };

  const onClick = () => {
    if (swallowClick.current) {
      swallowClick.current = false;
      return;
    }
    toggle();
  };

  const off = power === "off";
  const lit = say !== "off";
  return (
    <div ref={ref} data-live={shown ? "on" : "off"}>
      <div className={s.box}>
        <div ref={stage} className={`${s.stage} select-none`}>
          <div ref={win} className={s.window}>
            <div className="window relative overflow-hidden text-app-fg">
              <div aria-hidden className={s.glass} />
              <div className={s.screen} data-power={power}>
                <RestartApp tabs={tabs} pane={pane} waking={waking} />
                <div aria-hidden className={s.wash} />
              </div>
              <div aria-hidden className={s.beam} data-power={power} />
              <div ref={dim} aria-hidden className={s.dim} />
            </div>
          </div>

          <p className={`${s.status} t-label`} aria-live="polite">
            <LitMark lit={lit} />
            <span key={say} className={`${s.say} ${lit ? "text-ash" : "text-smoke"}`}>
              {SAY[say]}
            </span>
          </p>

          <svg aria-hidden className={s.cord}>
            <path ref={cordOuter} fill="none" stroke="rgb(237 236 231 / 0.17)" strokeWidth={6.5} strokeLinecap="round" />
            <path ref={cordCore} fill="none" stroke="#1d1d20" strokeWidth={4.5} strokeLinecap="round" />
            <path
              ref={cordSheen}
              fill="none"
              stroke="rgb(237 236 231 / 0.2)"
              strokeWidth={1}
              strokeLinecap="round"
              transform="translate(0 -1)"
            />
            {/* where the cord leaves the window */}
            <rect ref={grommet} width={16} height={8} rx={3} fill="#1f1f22" stroke="rgb(237 236 231 / 0.16)" strokeWidth={1} />
          </svg>

          <button
            ref={plugEl}
            type="button"
            className={s.plug}
            style={{ visibility: "hidden" }}
            data-led={led}
            aria-label={off ? "plug it back in" : "pull the plug"}
            onPointerDown={onPointerDown}
            onPointerMove={onPointerMove}
            onPointerUp={onPointerUp}
            onPointerCancel={onPointerUp}
            onClick={onClick}
          >
            <PlugArt artRef={plugArt} ledRef={ledEl} />
          </button>

          <div ref={socket} aria-hidden className={s.socket}>
            <SocketArt flashRef={flashEl} />
          </div>

          <Callout ref={note} dir="up-right" shown={fresh}>
            drag me
          </Callout>
        </div>
      </div>

      <div className="mt-5 flex flex-wrap items-center gap-x-4 gap-y-3">
        <KeyButton labels={["pull the plug", "plug it back in"]} showing={off ? 1 : 0} keys="p" onClick={onToggle} />
        <span className="t-small text-smoke">or drag the plug out of the wall, and back</span>
      </div>
    </div>
  );
}

// Within the cord's reach of the port: exactly, or giving more and more
// past it.
function reachOf(g: Geo, px: number, py: number, give: boolean) {
  const ex = g.home.x + px - BACK - g.port.x;
  const ey = g.home.y + py - g.port.y - 6;
  const r = Math.hypot(ex, ey);
  if (r <= g.len) return { x: px, y: py };
  const rr = give ? g.len + rubber(r - g.len, 70) : g.len;
  return { x: px + (ex / r) * (rr - r), y: py + (ey / r) * (rr - r) };
}

// Where a plug out of the wall comes to rest: within the cord's reach and
// the drawing.
function restIn(g: Geo, px: number, py: number) {
  const p = reachOf(g, px, py, false);
  return { x: clamp(p.x, g.bounds.x0, g.bounds.x1), y: clamp(p.y, g.bounds.y0, g.bounds.y1) };
}

function clamp(v: number, lo: number, hi: number) {
  return Math.max(lo, Math.min(hi, v));
}

function f(n: number) {
  return n.toFixed(1);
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
