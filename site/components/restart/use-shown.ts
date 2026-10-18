"use client";

import { useEffect, useRef, useState } from "react";

// True while the element is on screen and the tab is in front, like
// useVisible, but it also calls `onChange` from the observer itself, so a
// demo can pause or finish its script the moment it leaves, without an
// effect that only exists to react to the flag.
export function useShown<T extends Element = HTMLDivElement>(
  onChange?: (shown: boolean) => void,
  rootMargin = "0px",
) {
  const ref = useRef<T>(null);
  const [shown, setShown] = useState(false);
  const cb = useRef(onChange);
  useEffect(() => {
    cb.current = onChange;
  });

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    let onScreen = false;
    let last = false;
    const emit = () => {
      const now = onScreen && !document.hidden;
      if (now === last) return;
      last = now;
      setShown(now);
      cb.current?.(now);
    };
    const io = new IntersectionObserver(([e]) => {
      onScreen = e.isIntersecting;
      emit();
    }, { rootMargin });
    io.observe(el);
    document.addEventListener("visibilitychange", emit);
    return () => {
      io.disconnect();
      document.removeEventListener("visibilitychange", emit);
    };
  }, [rootMargin]);

  return [ref, shown] as const;
}
