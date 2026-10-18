"use client";

import { useEffect, useRef } from "react";

// A key that works on the page, written the app's way ("d", "alt+g",
// "alt+shift+z"). Matched by the key's place (KeyboardEvent.code), so a
// Mac's Option layer or another layout still matches. Ignored while you type
// in a field, unless it has a modifier.
export function useHotkey(keys: string | undefined, run: (e: KeyboardEvent) => void) {
  const runRef = useRef(run);
  useEffect(() => {
    runRef.current = run;
  });

  useEffect(() => {
    if (!keys) return;
    const parts = keys.toLowerCase().split("+");
    const main = parts[parts.length - 1];
    const want = { alt: parts.includes("alt"), shift: parts.includes("shift"), ctrl: parts.includes("ctrl") };
    const code =
      main === "/" ? "Slash" : main === "," ? "Comma" : /^[a-z]$/.test(main) ? `Key${main.toUpperCase()}` : /^\d$/.test(main) ? `Digit${main}` : main;

    const onKey = (e: KeyboardEvent) => {
      if (e.metaKey || e.repeat) return;
      if (e.altKey !== want.alt || e.shiftKey !== want.shift || e.ctrlKey !== want.ctrl) return;
      if (e.code !== code && e.key.toLowerCase() !== main) return;
      const t = e.target as HTMLElement | null;
      const typing = t && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName));
      if (typing && !want.alt && !want.ctrl) return;
      e.preventDefault();
      runRef.current(e);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [keys]);
}
