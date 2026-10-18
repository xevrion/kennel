// Talk to the night wall (components/background/night-wall.tsx) from any
// section, without importing it: a demo can wake the lights around a point
// or put the whole wall to bed.

export type WallEvent =
  | { type: "wake"; x: number; y: number } // a porchlight ring from a viewport point
  | { type: "sleep" } // every light out, and none for a few seconds
  | { type: "burst"; x: number; y: number; count?: number }; // a few lights near a point

export const WALL_EVENT = "kennel:wall";

export function wall(event: WallEvent) {
  if (typeof window === "undefined") return;
  window.dispatchEvent(new CustomEvent<WallEvent>(WALL_EVENT, { detail: event }));
}

// The centre of an element, in viewport coordinates, for wall({type:"wake"}).
export function centerOf(el: Element) {
  const r = el.getBoundingClientRect();
  return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
}
