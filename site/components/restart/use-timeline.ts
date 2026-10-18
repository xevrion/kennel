"use client";

import { useCallback, useEffect, useMemo, useRef } from "react";

// Every timer a story demo sets lives here, so one call clears them all:
// when the demo leaves the screen, the tab goes to the background, or the
// component unmounts. The three story demos (restart, sleep, needs you)
// share it.
export function useTimeline() {
  const ids = useRef(new Set<number>());

  const at = useCallback((ms: number, fn: () => void) => {
    const id = window.setTimeout(() => {
      ids.current.delete(id);
      fn();
    }, ms);
    ids.current.add(id);
  }, []);

  const clear = useCallback(() => {
    for (const id of ids.current) window.clearTimeout(id);
    ids.current.clear();
  }, []);

  const busy = useCallback(() => ids.current.size > 0, []);

  useEffect(() => clear, [clear]);

  return useMemo(() => ({ at, clear, busy }), [at, clear, busy]);
}
