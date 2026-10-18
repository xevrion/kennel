"use client";

import { useSyncExternalStore } from "react";

// Which section is in the middle of the screen. Sections report themselves
// (components/ui/frame.tsx); the nav shows it as a path, and the section's
// rule marks wake while it is the active one.

let current = "";
const listeners = new Set<() => void>();

export function setActiveSection(id: string) {
  if (id === current) return;
  current = id;
  for (const l of listeners) l();
}

export function getActiveSection() {
  return current;
}

function subscribe(l: () => void) {
  listeners.add(l);
  return () => listeners.delete(l);
}

export function useActiveSection() {
  return useSyncExternalStore(
    subscribe,
    () => current,
    () => "",
  );
}
