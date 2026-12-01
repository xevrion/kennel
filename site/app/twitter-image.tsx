import { card } from "./_og/card";

// X shows a large card at 2:1, so it gets the same card cut to 1200x600
// instead of a 1.91:1 one it would crop.
export const dynamic = "force-static";

// What the picture shows, for screen readers and for search.
export const alt =
  "Kennel: every coding agent, one window. Close it, they come back. The app's window below, a sidebar of agent tabs beside a Claude Code session at work.";
export const size = { width: 1200, height: 600 };
export const contentType = "image/png";

export default function Image() {
  return card(size);
}
