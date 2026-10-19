"use client";

import { useEffect, useRef } from "react";

// One small "this is alive" nudge per demo per visit: `onLook` runs once,
// a moment after the element is well in view (most of it, or most of the
// screen for one taller than the screen), and never again until the page
// loads anew. Not under reduced motion, where the demo's porchlight button
// and its note are the cue instead. Touching the demo first (`lookedAt`)
// cancels it: it has done its job.

const seen = new Set<string>();

export function lookedAt(id: string) {
  seen.add(id);
}

export function useFirstLook<T extends Element>(
  ref: React.RefObject<T | null>,
  id: string,
  onLook: () => void,
  delay = 450,
) {
  const cb = useRef(onLook);
  useEffect(() => {
    cb.current = onLook;
  });

  useEffect(() => {
    const el = ref.current;
    if (!el || seen.has(id)) return;
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    let timer = 0;
    const io = new IntersectionObserver(
      ([e]) => {
        window.clearTimeout(timer);
        const tall = Math.min(e.boundingClientRect.height, window.innerHeight) || 1;
        const share = e.intersectionRect.height / tall;
        if (!e.isIntersecting || share < 0.7 || document.hidden) return;
        timer = window.setTimeout(() => {
          if (seen.has(id) || document.hidden) return;
          seen.add(id);
          io.disconnect();
          cb.current();
        }, delay);
      },
      { threshold: [0, 0.2, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1] },
    );
    io.observe(el);
    return () => {
      window.clearTimeout(timer);
      io.disconnect();
    };
  }, [ref, id, delay]);
}
