import { card } from "./_og/card";

// The link card for every page (app/_og/card.tsx draws it). Built once,
// into the static site.
export const dynamic = "force-static";

// What the picture shows, for screen readers and for search.
export const alt =
  "Kennel: every coding agent, one window. Close it, they come back. The app's window below, a sidebar of agent tabs beside a Claude Code session at work.";
export const size = { width: 1200, height: 630 };
export const contentType = "image/png";

export default function Image() {
  return card(size);
}
