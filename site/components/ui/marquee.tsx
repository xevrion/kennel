"use client";

import { Children, useEffect, useRef } from "react";

// A marquee that eases to a stop when you hover it or focus something in
// it, and eases back up when you leave: the speed is a value that glides
// toward its target, not a pause switch. It runs only while on screen and
// while the tab is in front, and stops its loop entirely once it has
// stopped. Reduced motion keeps it moving, at a third of the speed.
//
//   <Marquee speed={28}>{items}</Marquee>   // px per second
//   <Marquee reverse />                      // runs left to right
//   <Marquee held={searching} />             // held still from outside, same glide

export function Marquee({
  children,
  speed = 28,
  reverse = false,
  held = false,
  gap = 12,
  className = "",
  fade = 72,
}: {
  children: React.ReactNode;
  speed?: number;
  reverse?: boolean;
  /** Ease to a stop and stay there, whatever the pointer does. */
  held?: boolean;
  /** px between items, and between the two copies. */
  gap?: number;
  className?: string;
  /** px of the masked edge on each side. */
  fade?: number;
}) {
  const box = useRef<HTMLDivElement>(null);
  const track = useRef<HTMLDivElement>(null);
  // The loop below reads `held` through this, so changing it glides the
  // speed instead of restarting the loop.
  const hold = useRef<(held: boolean) => void>(() => {});
  const heldNow = useRef(held);

  useEffect(() => {
    heldNow.current = held;
    hold.current(held);
  }, [held]);

  useEffect(() => {
    const el = box.current!;
    const tr = track.current!;
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    const full = speed * (reduce ? 0.33 : 1);
    let v = full;
    let target = full;
    let x = 0;
    let half = 0;
    let raf = 0;
    let last = 0;
    let onScreen = false;
    let hovering = false;
    let focused = false;

    const measure = () => {
      // One copy plus the gap after it: the distance before the loop repeats.
      half = (tr.scrollWidth + gap) / 2;
    };

    const frame = (t: number) => {
      const dt = Math.min(64, t - last) / 1000;
      last = t;
      // Slowing down takes about 0.7 s, speeding up about 0.9 s.
      const tau = target < v ? 0.23 : 0.3;
      v += (target - v) * (1 - Math.exp(-dt / tau));
      if (Math.abs(target - v) < 0.05) v = target;
      x = (x + v * dt) % (half || 1);
      tr.style.transform = `translate3d(${reverse ? x - half : -x}px, 0, 0)`;
      if (v === 0 && target === 0) {
        // Park on a whole device pixel, so the items' 1 px edges are sharp
        // while it stands still.
        const dpr = window.devicePixelRatio || 1;
        const o = reverse ? x - half : -x;
        tr.style.transform = `translate3d(${Math.round(o * dpr) / dpr}px, 0, 0)`;
        raf = 0;
        return;
      }
      raf = requestAnimationFrame(frame);
    };

    const sync = () => {
      target = hovering || focused || heldNow.current ? 0 : full;
      const shouldRun = onScreen && !document.hidden && (v !== 0 || target !== 0);
      if (shouldRun && !raf) {
        last = performance.now();
        raf = requestAnimationFrame(frame);
      } else if (!shouldRun && raf) {
        cancelAnimationFrame(raf);
        raf = 0;
      }
    };

    const io = new IntersectionObserver(([e]) => {
      onScreen = e.isIntersecting;
      sync();
    });
    io.observe(el);
    const ro = new ResizeObserver(measure);
    ro.observe(tr);
    measure();

    // A mouse stops it by hovering. A finger stops it by resting on it, and
    // lets go 400 ms after lifting (so a tap can be read), or at once when
    // the touch turns into a scroll (pointercancel). A touch also fires
    // pointerleave right after pointerup, so leave only counts for a mouse.
    let release = 0;
    const enter = (e: PointerEvent) => {
      if (e.pointerType === "mouse") {
        hovering = true;
        sync();
      }
    };
    const leave = (e: PointerEvent) => {
      if (e.pointerType !== "mouse") return;
      hovering = false;
      sync();
    };
    const touchDown = (e: PointerEvent) => {
      if (e.pointerType === "mouse") return;
      clearTimeout(release);
      hovering = true;
      sync();
    };
    const touchUp = (e: PointerEvent) => {
      if (e.pointerType === "mouse") return;
      clearTimeout(release);
      const go = () => {
        hovering = false;
        sync();
      };
      if (e.type === "pointercancel") go();
      else release = window.setTimeout(go, 400);
    };
    const fin = () => {
      focused = el.matches(":focus-within");
      sync();
    };
    // Focus moving between two items inside fires out, then in: wait a
    // frame so the row doesn't lurch forward in between.
    let fout = 0;
    const foutLater = () => {
      cancelAnimationFrame(fout);
      fout = requestAnimationFrame(fin);
    };
    hold.current = () => sync();
    el.addEventListener("pointerenter", enter);
    el.addEventListener("pointerleave", leave);
    el.addEventListener("pointerdown", touchDown);
    el.addEventListener("pointerup", touchUp);
    el.addEventListener("pointercancel", touchUp);
    el.addEventListener("focusin", fin);
    el.addEventListener("focusout", foutLater);
    document.addEventListener("visibilitychange", sync);
    return () => {
      cancelAnimationFrame(raf);
      cancelAnimationFrame(fout);
      clearTimeout(release);
      hold.current = () => {};
      io.disconnect();
      ro.disconnect();
      el.removeEventListener("pointerenter", enter);
      el.removeEventListener("pointerleave", leave);
      el.removeEventListener("pointerdown", touchDown);
      el.removeEventListener("pointerup", touchUp);
      el.removeEventListener("pointercancel", touchUp);
      el.removeEventListener("focusin", fin);
      el.removeEventListener("focusout", foutLater);
      document.removeEventListener("visibilitychange", sync);
    };
  }, [speed, reverse, gap]);

  const items = Children.toArray(children);
  const mask = `linear-gradient(to right, transparent, black ${fade}px, black calc(100% - ${fade}px), transparent)`;
  return (
    <div ref={box} className={`overflow-hidden ${className}`} style={{ maskImage: mask }}>
      <div ref={track} className="flex w-max will-change-transform" style={{ gap }}>
        <div className="flex flex-none" style={{ gap }}>
          {items}
        </div>
        <div className="flex flex-none" style={{ gap }} aria-hidden inert>
          {items}
        </div>
      </div>
    </div>
  );
}
