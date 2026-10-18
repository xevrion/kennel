"use client";

import { useEffect, useRef, useState } from "react";
import { WALL_EVENT, type WallEvent } from "@/lib/wall";

// The night wall: kennel's background. A wall of small panes, the shape of
// the panes in kennel's icon, like the windows of a house at night. Each is
// a session. Most are asleep (a faint outline). Scrolling turns lights on at
// the edge where new content comes in, the pointer carries a little
// lamplight with it, and a click sends out a porchlight ring. Every light
// goes back to sleep on its own, and when the last one is out the loop stops:
// nothing ticks at rest, the same promise the app makes.
//
// The outlines are a CSS pattern (free to draw); only lit panes go on the
// canvas. The wall drifts at a third of the scroll speed, so it sits behind
// the page.

const PANE_W = 12;
const PANE_H = 9;
const PITCH_X = 20;
const PITCH_Y = 17;
const RADIUS = 2;
const PARALLAX = 0.35;
const COLUMN = 1200; // the content column; the wall is brightest outside it

// A light, keyed by its pane on the wall.
type Light = {
  a: number; // current brightness 0..1
  peak: number;
  delay: number; // ms before it comes on
  hold: number; // ms it stays on
  decay: number; // ms to go dark again
  porch: boolean; // porchlight instead of lamplight
  phase: 0 | 1 | 2; // waking, on, going to sleep
};

type Ring = { x: number; y: number; r: number; seen: Set<number> };

const OUTLINE = (alpha: number) =>
  `url("data:image/svg+xml,${encodeURIComponent(
    `<svg xmlns='http://www.w3.org/2000/svg' width='${PITCH_X}' height='${PITCH_Y}'><rect x='0.5' y='0.5' width='${PANE_W - 1}' height='${PANE_H - 1}' rx='${RADIUS}' fill='none' stroke='rgb(237,236,231)' stroke-opacity='${alpha}'/></svg>`,
  )}")`;

const GRAIN = `url("data:image/svg+xml,${encodeURIComponent(
  `<svg xmlns='http://www.w3.org/2000/svg' width='180' height='180'><filter id='n'><feTurbulence type='fractalNoise' baseFrequency='0.9' numOctaves='2' stitchTiles='stitch'/><feColorMatrix values='0 0 0 0 1  0 0 0 0 1  0 0 0 0 1  0 0 0 0.55 0'/></filter><rect width='100%' height='100%' filter='url(#n)'/></svg>`,
)}")`;

export function NightWall() {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const gridRef = useRef<HTMLDivElement>(null);
  const heroRef = useRef<HTMLDivElement>(null);
  const [shown, setShown] = useState(false);

  useEffect(() => {
    const canvas = canvasRef.current!;
    const grid = gridRef.current!;
    const hero = heroRef.current!;
    const ctx = canvas.getContext("2d")!;
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const finePointer = window.matchMedia("(hover: hover) and (pointer: fine)").matches;
    const parallax = reduce ? 0 : PARALLAX;

    let W = 0;
    let H = 0;
    let dpr = 1;
    let x0 = 0;
    let off = 0;
    let heroFactor = 1;
    let lastY = window.scrollY;
    let quietUntil = 0;
    let raf = 0;
    let running = false;
    let last = 0;
    let lastPointer = 0;
    const lights = new Map<number, Light>();
    const rings: Ring[] = [];

    const key = (col: number, row: number) => row * 1024 + col;

    function layout() {
      // The page's own width, without the scrollbar, so the canvas is not
      // stretched over it and every lit pane lands on its outline.
      W = document.documentElement.clientWidth;
      H = window.innerHeight;
      dpr = Math.min(2, window.devicePixelRatio || 1);
      canvas.width = Math.round(W * dpr);
      canvas.height = Math.round(H * dpr);
      canvas.style.width = `${W}px`;
      canvas.style.height = `${H}px`;
      // Columns line up with the middle of the page.
      // Whole pixels, so 1 px outlines stay sharp.
      x0 = Math.round((((W / 2 - PANE_W / 2) % PITCH_X) + PITCH_X) % PITCH_X);
      grid.style.backgroundPosition = `${x0}px 0`;
      hero.style.backgroundPosition = `${x0}px 0`;
      onScroll(true);
    }

    // How much of a light shows at a point: full in the side gutters and the
    // top of the hero, faint behind the text column.
    function weight(x: number, y: number) {
      let g = 0.3;
      if (W >= 900) {
        const left = (W - COLUMN) / 2;
        const inside = Math.min(x - left, left + COLUMN - x);
        g = inside <= 0 ? 1 : Math.max(0.16, 1 - inside / 150);
      }
      const t = Math.min(1, Math.max(0, (y - 0.3 * H) / (0.45 * H)));
      const h = heroFactor * (1 - t * t * (3 - 2 * t));
      // A phone has no gutters: every light lands behind text, so the hero's
      // lights stay softer there.
      return Math.max(g, h * (W >= 900 ? 0.9 : 0.45));
    }

    function light(x: number, y: number, o: Partial<Light> = {}) {
      const col = Math.round((x - x0 - PANE_W / 2) / PITCH_X);
      const row = Math.floor((y + off) / PITCH_Y);
      if (col < 0 || col > 1023) return;
      const k = key(col, row);
      const was = lights.get(k);
      lights.set(k, {
        a: was?.a ?? 0,
        peak: Math.max(o.peak ?? 0.8, was && was.phase < 2 ? was.peak : 0),
        delay: o.delay ?? 0,
        hold: o.hold ?? 900,
        decay: o.decay ?? 1700,
        porch: o.porch ?? false,
        phase: 0,
      });
    }

    function pickX() {
      // Prefer the gutters, where the wall is meant to be seen.
      for (let i = 0; i < 5; i++) {
        const x = Math.random() * W;
        if (Math.random() < weight(x, H)) return x;
      }
      return Math.random() * W;
    }

    function frame(t: number) {
      const dt = Math.min(64, t - last);
      last = t;

      for (const [k, l] of lights) {
        if (l.delay > 0) {
          l.delay -= dt;
          continue;
        }
        if (l.phase === 0) {
          l.a += (l.peak - l.a) * (1 - Math.exp(-dt / (reduce ? 220 : 60)));
          if (l.a >= l.peak * 0.97) l.phase = 1;
        } else if (l.phase === 1) {
          l.hold -= dt;
          if (l.hold <= 0) l.phase = 2;
        } else {
          l.a -= (dt / l.decay) * l.peak;
          if (l.a <= 0.01) lights.delete(k);
        }
      }

      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, W, H);

      // Rings are drawn fresh each frame as a band of porchlight panes
      // (tint falls off with distance from the ring's edge), so they read
      // as a ring, not a disc. A few panes they pass wake up in lamplight.
      for (let i = rings.length - 1; i >= 0; i--) {
        const ring = rings[i];
        ring.r += dt * 0.8;
        const band = 18;
        const fall = Math.max(0, 1 - ring.r / 820);
        if (fall <= 0) {
          rings.splice(i, 1);
          continue;
        }
        const r0 = Math.max(0, ring.r - band);
        const r1 = ring.r + band;
        const rowA = Math.floor((ring.y - r1 + off) / PITCH_Y);
        const rowB = Math.floor((ring.y + r1 + off) / PITCH_Y);
        for (let row = rowA; row <= rowB; row++) {
          const y = row * PITCH_Y - off;
          if (y < -PITCH_Y || y > H) continue;
          const dy = y + PANE_H / 2 - ring.y;
          if (Math.abs(dy) > r1) continue;
          const span = Math.sqrt(r1 * r1 - dy * dy);
          const colA = Math.max(0, Math.floor((ring.x - span - x0) / PITCH_X));
          const colB = Math.min(1023, Math.ceil((ring.x + span - x0) / PITCH_X));
          for (let col = colA; col <= colB; col++) {
            const x = x0 + col * PITCH_X;
            const d = Math.hypot(x + PANE_W / 2 - ring.x, dy);
            if (d < r0 || d > r1) continue;
            const tint = 1 - Math.abs(d - ring.r) / band;
            const a = tint * fall * weight(x, y);
            if (a > 0.02) {
              ctx.beginPath();
              ctx.roundRect(x + 0.5, y + 0.5, PANE_W - 1, PANE_H - 1, RADIUS);
              ctx.fillStyle = `rgba(255,162,26,${(a * 0.75).toFixed(3)})`;
              ctx.fill();
            }
            const k = key(col, row);
            if (tint > 0.8 && !ring.seen.has(k)) {
              ring.seen.add(k);
              if (Math.random() < 0.12 * fall) {
                light(x + PANE_W / 2, y + 1, { peak: 0.5 + 0.4 * fall, hold: 200 + Math.random() * 500 });
              }
            }
          }
        }
      }
      for (const [k, l] of lights) {
        if (l.a <= 0.01) continue;
        const col = k % 1024;
        const row = Math.floor(k / 1024);
        const x = x0 + col * PITCH_X;
        const y = row * PITCH_Y - off;
        if (y < -PITCH_Y || y > H) continue;
        const a = l.a * weight(x, y);
        ctx.beginPath();
        // The same box as the outline tile: inset half a pixel, so a 1 px
        // stroke sits on whole pixels.
        ctx.roundRect(x + 0.5, y + 0.5, PANE_W - 1, PANE_H - 1, RADIUS);
        if (l.porch) {
          ctx.fillStyle = `rgba(255,162,26,${(a * 0.7).toFixed(3)})`;
          ctx.fill();
        } else {
          ctx.fillStyle = `rgba(246,241,228,${(a * 0.22).toFixed(3)})`;
          ctx.fill();
          ctx.strokeStyle = `rgba(246,241,228,${(a * 0.3).toFixed(3)})`;
          ctx.lineWidth = 1;
          ctx.stroke();
        }
      }

      if (lights.size || rings.length) {
        raf = requestAnimationFrame(frame);
      } else {
        running = false;
      }
    }

    function kick() {
      if (running || document.hidden) return;
      running = true;
      last = performance.now();
      raf = requestAnimationFrame(frame);
    }

    function onScroll(silent = false) {
      const y = window.scrollY;
      const dy = y - lastY;
      lastY = y;
      // Whole pixels too: a fractional drift blurs every outline.
      off = Math.round(y * parallax);
      grid.style.transform = `translate3d(0, ${-(off % PITCH_Y)}px, 0)`;
      hero.style.transform = grid.style.transform;
      heroFactor = Math.max(0, 1 - y / (H * 0.8));
      hero.style.opacity = String(heroFactor);
      if (silent) return kick();

      if (performance.now() > quietUntil && Math.abs(dy) > 2) {
        // Lights come on where new rooms come into view.
        const n = reduce ? 1 : Math.min(9, Math.ceil(Math.abs(dy) / 22));
        for (let i = 0; i < n; i++) {
          const band = dy > 0 ? [0.55, 1] : [0, 0.45];
          const sy = H * (band[0] + Math.random() * (band[1] - band[0]));
          light(pickX(), sy, {
            peak: 0.55 + Math.random() * 0.45,
            hold: 300 + Math.random() * 1500,
            decay: reduce ? 1200 : 1500 + Math.random() * 900,
            porch: Math.random() < 0.02,
          });
        }
      }
      kick();
    }

    function onPointerMove(e: PointerEvent) {
      if (e.pointerType !== "mouse") return;
      const now = performance.now();
      if (now - lastPointer < 45) return;
      lastPointer = now;
      const n = 1 + (Math.random() < 0.5 ? 1 : 0);
      for (let i = 0; i < n; i++) {
        const ang = Math.random() * Math.PI * 2;
        const d = Math.random() * 64;
        light(e.clientX + Math.cos(ang) * d, e.clientY + Math.sin(ang) * d, {
          peak: 0.45 + Math.random() * 0.4,
          hold: 150 + Math.random() * 450,
          decay: 1100 + Math.random() * 700,
        });
      }
      kick();
    }

    function burst(x: number, y: number, count = 10) {
      for (let i = 0; i < count; i++) {
        const ang = Math.random() * Math.PI * 2;
        const d = Math.random() * 90;
        light(x + Math.cos(ang) * d, y + Math.sin(ang) * d, {
          peak: 0.6 + Math.random() * 0.4,
          delay: reduce ? 0 : Math.random() * 240,
          hold: 400 + Math.random() * 800,
        });
      }
      kick();
    }

    function wake(x: number, y: number) {
      if (reduce) return burst(x, y, 8);
      rings.push({ x, y, r: 0, seen: new Set() });
      kick();
    }

    function onPointerDown(e: PointerEvent) {
      if (e.button !== 0) return;
      wake(e.clientX, e.clientY);
    }

    function onWall(e: Event) {
      const ev = (e as CustomEvent<WallEvent>).detail;
      if (ev.type === "wake") wake(ev.x, ev.y);
      else if (ev.type === "burst") burst(ev.x, ev.y, ev.count);
      else if (ev.type === "sleep") {
        quietUntil = performance.now() + 2600;
        rings.length = 0;
        for (const l of lights.values()) {
          l.phase = 2;
          l.decay = 500;
          l.delay = 0;
        }
        kick();
      }
    }

    function onVisibility() {
      if (document.hidden) {
        cancelAnimationFrame(raf);
        running = false;
      } else if (lights.size || rings.length) kick();
    }

    layout();

    // Opening: a few lights come on around the headline, then go to sleep.
    for (let i = 0; i < 34; i++) {
      light(pickX(), Math.random() * H * 0.7, {
        peak: 0.5 + Math.random() * 0.5,
        delay: 250 + Math.random() * 1400,
        hold: 500 + Math.random() * 1800,
        decay: 1800 + Math.random() * 1200,
        porch: i === 0,
      });
    }
    kick();
    const showTimer = requestAnimationFrame(() => setShown(true));

    const scroll = () => onScroll();
    window.addEventListener("scroll", scroll, { passive: true });
    window.addEventListener("resize", layout);
    if (finePointer && !reduce) window.addEventListener("pointermove", onPointerMove, { passive: true });
    window.addEventListener("pointerdown", onPointerDown, { passive: true });
    window.addEventListener(WALL_EVENT, onWall);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      cancelAnimationFrame(raf);
      cancelAnimationFrame(showTimer);
      window.removeEventListener("scroll", scroll);
      window.removeEventListener("resize", layout);
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerdown", onPointerDown);
      window.removeEventListener(WALL_EVENT, onWall);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, []);

  return (
    <div
      aria-hidden
      className="pointer-events-none fixed inset-0 -z-10 overflow-hidden transition-opacity duration-[1200ms] ease-(--ease-wake)"
      style={{ opacity: shown ? 1 : 0 }}
    >
      {/* Asleep panes in the gutters. */}
      <div
        ref={gridRef}
        className="night-wall-gutters absolute inset-x-0 top-0"
        style={{ height: `calc(100% + ${PITCH_Y}px)`, backgroundImage: OUTLINE(0.06) }}
      />
      {/* Asleep panes across the hero, fading out as you scroll past it. */}
      <div
        ref={heroRef}
        className="absolute inset-x-0 top-0"
        style={{
          height: `calc(100% + ${PITCH_Y}px)`,
          backgroundImage: OUTLINE(0.045),
          maskImage: "linear-gradient(to bottom, black 0%, black 30%, transparent 72%)",
        }}
      />
      <canvas ref={canvasRef} className="absolute top-0 left-0" />
      <div className="absolute inset-0 opacity-[0.035]" style={{ backgroundImage: GRAIN, backgroundSize: "180px" }} />
    </div>
  );
}
