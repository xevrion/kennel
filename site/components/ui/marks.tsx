"use client";

import { BRAILLE, useTick } from "@/lib/ticker";

// kennel's four status marks, drawn as the app draws them
// (desktop/src/ui/marks.rs). They are the brand's alphabet: use them for
// state, never as decoration, and always with their meaning.
//
//   working  twelve spokes stepping round, lamplight   the agent is busy
//   waiting  a ring around a dot, porch               it needs you
//   running  a solid dot, muted gray                  a process runs (a shell, a build)
//   asleep   a hollow ring, smoke                     stopped, memory given back
//
// Only the waiting mark is in a strong color, as in the app. Inside a drawing
// of the app the marks take the app's own theme: waiting in its amber
// (--app-warn), the spinner in its working color, a running dot in its
// muted text. On the page itself (tone="page") they stay in the page's
// greys: porch, lamp and ash.

export type Status = "working" | "waiting" | "running" | "asleep";
export type Agent = "claude" | "codex" | "shell";
// Glyphs a preset carries in the app; pi's is drawn here too, so it sits on
// the same 14 px box and stroke as the rest instead of being a typed letter.
type Glyph = Agent | "pi";

export const statusLabel: Record<Status, string> = {
  working: "working",
  waiting: "waiting on you",
  running: "running",
  asleep: "asleep",
};

const SIZES = { sm: 10, md: 12, lg: 16, xl: 22 } as const;

// The app's spinner, spoke by spoke: from (x1, y1) to (x2, y2) in a 20 unit
// box, and how much of the color each keeps.
const SPOKES = [
  [10, 4.5, 10, 1, 1],
  [7.25, 5.24, 5.5, 2.21, 0.93],
  [5.24, 7.25, 2.21, 5.5, 0.86],
  [4.5, 10, 1, 10, 0.8],
  [5.24, 12.75, 2.21, 14.5, 0.73],
  [7.25, 14.76, 5.5, 17.79, 0.66],
  [10, 15.5, 10, 19, 0.59],
  [12.75, 14.76, 14.5, 17.79, 0.52],
  [14.76, 12.75, 17.79, 14.5, 0.45],
  [15.5, 10, 19, 10, 0.39],
  [14.76, 7.25, 17.79, 5.5, 0.32],
  [12.75, 5.24, 14.5, 2.21, 0.25],
] as const;

export function StatusMark({
  status,
  size = "sm",
  label = true,
  halo = false,
  tone = "app",
}: {
  status: Status;
  size?: keyof typeof SIZES;
  /** Off when a visible word next to it already says the state. */
  label?: boolean;
  /** A waiting mark sends out its ring (twice, then still). */
  halo?: boolean;
  /** "page" when the mark sits on the page, not in a drawing of the app. */
  tone?: "app" | "page";
}) {
  const px = SIZES[size];
  const stroke = px <= 12 ? 1.5 : px / 8;
  return (
    <span
      className="relative inline-flex flex-none items-center justify-center align-middle"
      style={{ width: px, height: px }}
      role={label ? "img" : undefined}
      aria-label={label ? statusLabel[status] : undefined}
      aria-hidden={label ? undefined : true}
    >
      {status === "working" && (
        // desktop/assets/icons/spinner.svg: the leading spoke at the top, the
        // ones behind it fading. `.spin` turns it a spoke at a time.
        <svg
          viewBox="0 0 20 20"
          className={`spin size-full ${tone === "page" ? "text-lamp" : "text-app-working"}`}
          fill="none"
          stroke="currentColor"
          strokeWidth={2}
          strokeLinecap="round"
        >
          {SPOKES.map(([x1, y1, x2, y2, o]) => (
            <path key={`${x1},${y1}`} d={`M${x1} ${y1}L${x2} ${y2}`} strokeOpacity={o} />
          ))}
        </svg>
      )}
      {status === "running" && (
        <span
          className={`rounded-full ${tone === "page" ? "bg-ash" : "bg-app-muted"}`}
          style={{ width: px * 0.56, height: px * 0.56 }}
        />
      )}
      {status === "waiting" && (
        <>
          {halo && (
            <span className={`halo absolute inset-0 rounded-full border ${tone === "page" ? "border-porch" : "border-app-warn"}`} />
          )}
          <span
            className={`flex size-full items-center justify-center rounded-full ${tone === "page" ? "border-porch" : "border-app-warn"}`}
            style={{ borderWidth: stroke }}
          >
            <span
              className={`rounded-full ${tone === "page" ? "bg-porch" : "bg-app-warn"}`}
              style={{ width: px * 0.36, height: px * 0.36 }}
            />
          </span>
        </>
      )}
      {status === "asleep" && (
        <span className={`rounded-full ${tone === "page" ? "border-smoke" : "border-app-asleep"}`} style={{ width: px * 0.8, height: px * 0.8, borderWidth: stroke }} />
      )}
    </span>
  );
}

// The braille spinner a working agent prints in its terminal. Ticks from the
// shared clock, and only while `active` (pass the result of useVisible).
export function Braille({ active, className = "" }: { active: boolean; className?: string }) {
  const n = useTick(80, active);
  return (
    <span aria-hidden className={`inline-block w-[1ch] font-term ${className}`}>
      {BRAILLE[n % BRAILLE.length]}
    </span>
  );
}

export function AgentGlyph({ agent, className = "" }: { agent: Glyph; className?: string }) {
  const common = {
    viewBox: "0 0 14 14",
    fill: "none",
    stroke: "currentColor",
    strokeWidth: 1.5,
    className: `size-3.5 flex-none ${className}`,
    "aria-hidden": true,
  } as const;
  if (agent === "claude")
    return (
      <svg {...common} strokeLinecap="round">
        <path d="M7 1.5v11M2.24 4.25l9.52 5.5M2.24 9.75l9.52-5.5" />
      </svg>
    );
  if (agent === "codex")
    return (
      <svg {...common} strokeLinejoin="round">
        <path d="M7 1.75 12.25 7 7 12.25 1.75 7z" />
      </svg>
    );
  if (agent === "pi")
    return (
      <svg {...common} strokeLinecap="round">
        <path d="M2.5 4h9M5.25 4v7M9 4v5.5c0 .9.5 1.5 1.5 1.5" />
      </svg>
    );
  return (
    <svg {...common} strokeLinecap="round">
      <path d="M7 1.25v11.5M9.75 4.1C9.5 3.2 8.4 2.75 7 2.75c-1.6 0-2.75.75-2.75 2S5.4 6.5 7 7s2.75 1 2.75 2.25S8.6 11.25 7 11.25c-1.45 0-2.55-.5-2.8-1.4" />
    </svg>
  );
}
