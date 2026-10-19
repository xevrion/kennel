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
//
// With a mouse it also has a little depth: the wall leans a few pixels
// away from the pointer, on a soft spring with no bounce, so it glides and
// settles, and the loop stops once it has. The lit panes are the nearer
// layer: they lead the outlines by a pixel or two while the wall moves and
// land back exactly on them when it stops. At rest both sit on whole device
// pixels, so every 1 px outline stays sharp. Not on a touch screen, and not
// under reduced motion.

const PANE_W = 12;
const PANE_H = 9;
const PITCH_X = 20;
const PITCH_Y = 17;
const RADIUS = 2;
const PARALLAX = 0.35;
const COLUMN = 1200; // the content column; the wall is brightest outside it
const SWAY_X = 6; // px the wall leans, at the far edge of the screen
const SWAY_Y = 4;
const SWAY_W = (2 * Math.PI) / 0.85; // the spring: critically damped, about 0.85 s to settle
const LEAD = 0.08; // s of the wall's speed the lit panes run ahead by
const PAD = 12; // px of canvas past each edge, so the lead never shows an edge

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

// One pane of pattern past each side and above, three below (the drift
// moves up to a pane up, the lean a few pixels either way).
const BLEED: React.CSSProperties = {
  left: -PITCH_X,
  right: -PITCH_X,
  top: -PITCH_Y,
  height: `calc(100% + ${4 * PITCH_Y}px)`,
};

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
    // The lean: where it is, how fast it moves, where it is going (px).
    const sway = { x: 0, y: 0, vx: 0, vy: 0, tx: 0, ty: 0, moving: false };
    // What the canvas is shifted by now (the lean plus the lit panes' lead),
    // so a light lit under the pointer lands on the pane under it.
    let litX = 0;
    let litY = 0;
    let painted = false;
    const lights = new Map<number, Light>();
    const rings: Ring[] = [];

    const key = (col: number, row: number) => row * 1024 + col;

    function layout() {
      // The page's own width, without the scrollbar, so the canvas is not
      // stretched over it and every lit pane lands on its outline.
      W = document.documentElement.clientWidth;
      H = window.innerHeight;
      dpr = Math.min(2, window.devicePixelRatio || 1);
      canvas.width = Math.round((W + 2 * PAD) * dpr);
      canvas.height = Math.round((H + 2 * PAD) * dpr);
      canvas.style.width = `${W + 2 * PAD}px`;
      canvas.style.height = `${H + 2 * PAD}px`;
      painted = true;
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

      if (sway.moving) {
        stepSway(dt / 1000);
        place();
      }

      // Nothing lit and nothing left on the canvas: only the lean moves.
      if (!lights.size && !rings.length && !painted) {
        if (sway.moving) raf = requestAnimationFrame(frame);
        else running = false;
        return;
      }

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

      // The canvas reaches PAD past every edge; draw in the page's own
      // coordinates.
      ctx.setTransform(dpr, 0, 0, dpr, PAD * dpr, PAD * dpr);
      ctx.clearRect(-PAD, -PAD, W + 2 * PAD, H + 2 * PAD);
      painted = lights.size > 0 || rings.length > 0;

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

      if (lights.size || rings.length || sway.moving) {
        raf = requestAnimationFrame(frame);
      } else {
        running = false;
      }
    }

    // One step of the lean's spring on each axis: critically damped, solved
    // exactly, so any frame length is stable and it never overshoots.
    function stepSway(dt: number) {
      const e = Math.exp(-SWAY_W * dt);
      const dx = sway.x - sway.tx;
      const cx = sway.vx + SWAY_W * dx;
      sway.x = sway.tx + (dx + cx * dt) * e;
      sway.vx = (sway.vx - SWAY_W * cx * dt) * e;
      const dy = sway.y - sway.ty;
      const cy = sway.vy + SWAY_W * dy;
      sway.y = sway.ty + (dy + cy * dt) * e;
      sway.vy = (sway.vy - SWAY_W * cy * dt) * e;
      const near =
        Math.abs(sway.x - sway.tx) < 0.02 &&
        Math.abs(sway.y - sway.ty) < 0.02 &&
        Math.abs(sway.vx) < 0.05 &&
        Math.abs(sway.vy) < 0.05;
      if (near) {
        sway.x = sway.tx;
        sway.y = sway.ty;
        sway.vx = 0;
        sway.vy = 0;
        sway.moving = false;
      }
    }

    // The wall's transforms: the scroll drift (whole pixels) plus the lean.
    // While it moves the lean is fractional, for a smooth glide; at rest it
    // lands on a whole device pixel, and the lit panes on the outlines.
    function place() {
      const px = window.devicePixelRatio || 1;
      const snap = (v: number) => (sway.moving ? v : Math.round(v * px) / px);
      const gx = snap(sway.x);
      const gy = snap(sway.y);
      const t = `translate3d(${gx}px, ${gy - (off % PITCH_Y)}px, 0)`;
      grid.style.transform = t;
      hero.style.transform = t;
      litX = sway.moving ? sway.x + sway.vx * LEAD : gx;
      litY = sway.moving ? sway.y + sway.vy * LEAD : gy;
      canvas.style.transform = `translate3d(${litX - PAD}px, ${litY - PAD}px, 0)`;
    }

    function leanTo(x: number, y: number) {
      sway.tx = -((x / W) * 2 - 1) * SWAY_X;
      sway.ty = -((y / H) * 2 - 1) * SWAY_Y;
      if (Math.abs(sway.tx - sway.x) > 0.01 || Math.abs(sway.ty - sway.y) > 0.01 || sway.vx || sway.vy) {
        sway.moving = true;
        kick();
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
      place();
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
      leanTo(e.clientX, e.clientY);
      const now = performance.now();
      if (now - lastPointer < 45) return;
      lastPointer = now;
      const n = 1 + (Math.random() < 0.5 ? 1 : 0);
      for (let i = 0; i < n; i++) {
        const ang = Math.random() * Math.PI * 2;
        const d = Math.random() * 64;
        light(e.clientX - litX + Math.cos(ang) * d, e.clientY - litY + Math.sin(ang) * d, {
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
      // From the pane under the pointer, wherever the lean has the wall.
      wake(e.clientX - litX, e.clientY - litY);
    }

    // The pointer left the window: the wall comes back to the middle.
    function onPointerOut(e: PointerEvent) {
      if (e.pointerType === "mouse" && !e.relatedTarget) leanTo(W / 2, H / 2);
    }

    function onWall(e: Event) {
      const ev = (e as CustomEvent<WallEvent>).detail;
      if (ev.type === "wake") wake(ev.x - litX, ev.y - litY);
      else if (ev.type === "burst") burst(ev.x - litX, ev.y - litY, ev.count);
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
    if (finePointer && !reduce) {
      window.addEventListener("pointermove", onPointerMove, { passive: true });
      document.addEventListener("pointerout", onPointerOut, { passive: true });
    }
    window.addEventListener("pointerdown", onPointerDown, { passive: true });
    window.addEventListener(WALL_EVENT, onWall);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      cancelAnimationFrame(raf);
      cancelAnimationFrame(showTimer);
      window.removeEventListener("scroll", scroll);
      window.removeEventListener("resize", layout);
      window.removeEventListener("pointermove", onPointerMove);
      document.removeEventListener("pointerout", onPointerOut);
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
      {/* Asleep panes in the gutters. Both pattern layers reach a whole pane
          past every edge (so the pattern still lines up), which leaves room
          for the scroll drift and the lean without showing an edge. */}
      <div
        ref={gridRef}
        className="night-wall-gutters absolute will-change-transform"
        style={{ ...BLEED, backgroundImage: OUTLINE(0.06) }}
      />
      {/* Asleep panes across the hero, fading out as you scroll past it. */}
      <div
        ref={heroRef}
        className="absolute will-change-transform"
        style={{
          ...BLEED,
          backgroundImage: OUTLINE(0.045),
          // 30% and 72% of the screen, measured in this taller box.
          maskImage: "linear-gradient(to bottom, black 0%, black 30%, transparent calc(72% - 20px))",
        }}
      />
      <canvas ref={canvasRef} className="absolute top-0 left-0 will-change-transform" />
      <div className="absolute inset-0 opacity-[0.035]" style={{ backgroundImage: GRAIN, backgroundSize: "180px" }} />
    </div>
  );
}
