"use client";

import { Children, useEffect, useRef } from "react";

// One row of the session wall. It drifts like the page's Marquee (eases to a
// stop when held or under the pointer, back up when let go), and it can also
// bring a match into view: given the ids of the sessions to show, it glides
// the shortest way to the nearest one, on a critically damped spring that
// starts from the row's current speed, and parks it clear of the search
// field. If a match is already in view it stays where it is.
//
// Items mark themselves with data-sid. At rest the row sits on a whole
// device pixel, so its hairlines stay crisp. Nothing runs while it is still,
// off screen or in a hidden tab. Reduced motion drifts at a third of the
// speed and fades a row to its match instead of sliding it there.

/** Rects (viewport coordinates) a match must not be parked behind. */
export type Avoid = () => DOMRect[];

const RESPONSE = 0.45; // s, the spring's response (no bounce)
const OMEGA = (2 * Math.PI) / RESPONSE;
const CLEAR = 40; // px kept between a parked match and the field

export function DriftRow({
  children,
  speed,
  reverse = false,
  held = false,
  seek,
  avoid,
  gap = 14,
  fade = 72,
  className = "",
}: {
  children: React.ReactNode;
  /** px per second. */
  speed: number;
  reverse?: boolean;
  /** Ease to a stop and stay there. */
  held?: boolean;
  /** Ids of the sessions in this row to bring into view, best first. */
  seek: number[];
  avoid?: Avoid;
  gap?: number;
  fade?: number;
  className?: string;
}) {
  const box = useRef<HTMLDivElement>(null);
  const track = useRef<HTMLDivElement>(null);
  const first = useRef<HTMLDivElement>(null);
  const api = useRef<{ sync: () => void; seek: (ids: number[]) => void }>({ sync: () => {}, seek: () => {} });
  const heldNow = useRef(held);
  const avoidNow = useRef(avoid);

  useEffect(() => {
    avoidNow.current = avoid;
  }, [avoid]);

  useEffect(() => {
    heldNow.current = held;
    api.current.sync();
  }, [held]);

  const seekKey = seek.join(",");
  useEffect(() => {
    api.current.seek(seekKey ? seekKey.split(",").map(Number) : []);
  }, [seekKey]);

  useEffect(() => {
    const el = box.current!;
    const tr = track.current!;
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const full = speed * (reduce ? 0.33 : 1);
    // x grows in the row's direction of travel, kept within one copy.
    let x = 0;
    let v = full;
    let mode: "cruise" | "seek" = "cruise";
    let xT = 0;
    let target = full;
    let half = 0;
    let raf = 0;
    let last = 0;
    let onScreen = false;
    let hovering = false;
    let fading: Animation | null = null;

    const measure = () => {
      half = (tr.scrollWidth + gap) / 2;
    };

    const apply = (rest = false) => {
      let o = reverse ? x - half : -x;
      if (rest) {
        const dpr = window.devicePixelRatio || 1;
        o = Math.round(o * dpr) / dpr;
      }
      tr.style.transform = `translate3d(${o}px, 0, 0)`;
    };

    const wrap = () => {
      if (!half) return;
      while (x >= half) {
        x -= half;
        xT -= half;
      }
      while (x < 0) {
        x += half;
        xT += half;
      }
    };

    const settled = () => (mode === "seek" ? x === xT && v === 0 : v === 0 && target === 0);

    const frame = (t: number) => {
      const dt = Math.min(64, t - last) / 1000;
      last = t;
      if (mode === "seek") {
        // A critically damped spring, stepped finely so a long frame
        // can't make it overshoot.
        let left = dt;
        while (left > 0) {
          const h = Math.min(left, 1 / 240);
          v += (-OMEGA * OMEGA * (x - xT) - 2 * OMEGA * v) * h;
          x += v * h;
          left -= h;
        }
        if (Math.abs(x - xT) < 0.05 && Math.abs(v) < 0.5) {
          x = xT;
          v = 0;
        }
      } else {
        // Slowing down takes about 0.7 s, speeding up about 0.9 s.
        const tau = target < v ? 0.23 : 0.3;
        v += (target - v) * (1 - Math.exp(-dt / tau));
        if (Math.abs(target - v) < 0.05) v = target;
        x += v * dt;
      }
      wrap();
      if (settled()) {
        apply(true);
        raf = 0;
        return;
      }
      apply();
      raf = requestAnimationFrame(frame);
    };

    const sync = () => {
      target = hovering || heldNow.current ? 0 : full;
      const run = onScreen && !document.hidden && !settled();
      if (run && !raf) {
        last = performance.now();
        raf = requestAnimationFrame(frame);
      } else if (!run && raf) {
        cancelAnimationFrame(raf);
        raf = 0;
        apply(true);
      }
    };

    // How far x must move to park the nearest of `ids` in view, or null.
    const travel = (ids: number[]) => {
      const B = el.getBoundingClientRect();
      if (!B.width || !half) return null;
      // Where an item may sit: inside the masked edges, and clear of the
      // field if the field covers this row.
      let spans: [number, number][] = [[fade + 12, B.width - fade - 12]];
      for (const r of avoidNow.current?.() ?? []) {
        if (r.bottom < B.top - 4 || r.top > B.bottom + 4) continue;
        const a = r.left - B.left - CLEAR;
        const b = r.right - B.left + CLEAR;
        spans = spans.flatMap(([lo, hi]): [number, number][] =>
          b <= lo || a >= hi ? [[lo, hi]] : ([[lo, Math.min(hi, a)], [Math.max(lo, b), hi]] as [number, number][]).filter(([l, h]) => h - l > 24),
        );
      }
      let best: number | null = null;
      for (const id of ids) {
        const item = first.current?.querySelector<HTMLElement>(`[data-sid="${id}"]`);
        if (!item) continue;
        const r = item.getBoundingClientRect();
        for (const start of [r.left - B.left, r.left - B.left - half, r.left - B.left + half]) {
          for (const [lo, hi] of spans) {
            // Too wide for the gap: start-aligned, so the title reads.
            const s = hi - r.width < lo ? lo : Math.min(Math.max(start, lo), hi - r.width);
            const d = s - start;
            if (best === null || Math.abs(d) < Math.abs(best)) best = d;
          }
        }
      }
      if (best === null) return null;
      // Screen offset to x: the row moves left as x grows, unless reversed.
      return reverse ? best : -best;
    };

    const seekTo = (ids: number[]) => {
      if (!ids.length) {
        if (mode === "seek") mode = "cruise";
        sync();
        return;
      }
      const dx = travel(ids);
      if (dx === null) return;
      if (reduce) {
        // No slide: the row fades out, moves, and fades back in.
        mode = "seek";
        v = 0;
        if (Math.abs(dx) < 2) {
          xT = x;
          sync();
          return;
        }
        fading?.cancel();
        fading = tr.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 120, easing: "ease", fill: "forwards" });
        fading.onfinish = () => {
          x += dx;
          wrap();
          xT = x;
          apply(true);
          fading?.cancel();
          fading = tr.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 200, easing: "ease" });
        };
        sync();
        return;
      }
      mode = "seek";
      xT = x + dx;
      sync();
    };

    api.current = { sync, seek: seekTo };

    const io = new IntersectionObserver(([e]) => {
      onScreen = e.isIntersecting;
      sync();
    });
    io.observe(el);
    const ro = new ResizeObserver(() => {
      measure();
      wrap();
      if (!raf) apply(true);
    });
    ro.observe(tr);
    measure();

    const enter = (e: PointerEvent) => {
      if (e.pointerType !== "mouse") return;
      hovering = true;
      sync();
    };
    const release = () => {
      hovering = false;
      sync();
    };
    // A touch "leaves" the moment the finger lifts; its own timer lets go.
    const leave = (e: PointerEvent) => {
      if (e.pointerType !== "touch") release();
    };
    // A finger on a row holds it too, so a phone can read a title as it
    // passes; it lets go a beat after the finger lifts, or at once when the
    // touch turns into a scroll (pointercancel). Same glide either way.
    let letGo = 0;
    const touch = (e: PointerEvent) => {
      if (e.pointerType !== "touch") return;
      clearTimeout(letGo);
      hovering = true;
      sync();
    };
    const lift = (e: PointerEvent) => {
      if (e.pointerType !== "touch") return;
      clearTimeout(letGo);
      letGo = window.setTimeout(release, e.type === "pointercancel" ? 0 : 400);
    };
    el.addEventListener("pointerenter", enter);
    el.addEventListener("pointerleave", leave);
    el.addEventListener("pointerdown", touch);
    el.addEventListener("pointerup", lift);
    el.addEventListener("pointercancel", lift);
    document.addEventListener("visibilitychange", sync);
    return () => {
      cancelAnimationFrame(raf);
      fading?.cancel();
      api.current = { sync: () => {}, seek: () => {} };
      io.disconnect();
      ro.disconnect();
      clearTimeout(letGo);
      el.removeEventListener("pointerenter", enter);
      el.removeEventListener("pointerleave", leave);
      el.removeEventListener("pointerdown", touch);
      el.removeEventListener("pointerup", lift);
      el.removeEventListener("pointercancel", lift);
      document.removeEventListener("visibilitychange", sync);
    };
  }, [speed, reverse, gap, fade]);

  const items = Children.toArray(children);
  const mask = `linear-gradient(to right, transparent, black ${fade}px, black calc(100% - ${fade}px), transparent)`;
  return (
    <div ref={box} className={`overflow-hidden ${className}`} style={{ maskImage: mask }}>
      <div ref={track} className="flex w-max will-change-transform" style={{ gap }}>
        <div ref={first} className="flex flex-none" style={{ gap }}>
          {items}
        </div>
        {/* Hidden from assistive tech but not inert: a lit match in this
            copy opens on a tap like its twin (nothing in it takes focus). */}
        <div className="flex flex-none" style={{ gap }} aria-hidden>
          {items}
        </div>
      </div>
    </div>
  );
}
