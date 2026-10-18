"use client";

import { useEffect, useState } from "react";

// One clock for every small loop on the page (braille spinners, typed lines,
// elapsed timers). A component asks for ticks only while it is visible; when
// nobody asks, the interval is cleared and nothing runs.

type Sub = { every: number; last: number; fn: (n: number) => void; n: number };
const subs = new Set<Sub>();
let timer: ReturnType<typeof setInterval> | null = null;
const BASE = 40;

function ensure() {
  if (subs.size && !timer) {
    timer = setInterval(() => {
      const now = performance.now();
      for (const s of subs) {
        if (now - s.last >= s.every) {
          s.last = now;
          s.n += 1;
          s.fn(s.n);
        }
      }
    }, BASE);
  } else if (!subs.size && timer) {
    clearInterval(timer);
    timer = null;
  }
}

// Returns a counter that goes up every `every` ms while `active` is true.
export function useTick(every: number, active: boolean) {
  const [n, setN] = useState(0);
  useEffect(() => {
    if (!active) return;
    const sub: Sub = { every, last: performance.now(), fn: setN, n: 0 };
    subs.add(sub);
    ensure();
    return () => {
      subs.delete(sub);
      ensure();
    };
  }, [every, active]);
  return n;
}

export const BRAILLE = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
