"use client";

import { useId } from "react";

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
// The marks a tab can carry here; pi's logo is drawn too.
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

// What a tab runs, as the app draws it (desktop/src/ui/marks.rs and
// logos.rs): claude and codex in their own logos, in the colors the app's
// kennel and kennel light themes draw them (--app-claude, --app-codex-*,
// which logos.rs's tests keep in step), pi's in the text color, and
// kennel's own terminal for a shell. The logos fill their square, so they
// sit a size smaller than the box, as in the app.
const CLAUDE = "M4.709 15.955l4.72-2.647.08-.23-.08-.128H9.2l-.79-.048-2.698-.073-2.339-.097-2.266-.122-.571-.121L0 11.784l.055-.352.48-.321.686.06 1.52.103 2.278.158 1.652.097 2.449.255h.389l.055-.157-.134-.098-.103-.097-2.358-1.596-2.552-1.688-1.336-.972-.724-.491-.364-.462-.158-1.008.656-.722.881.06.225.061.893.686 1.908 1.476 2.491 1.833.365.304.145-.103.019-.073-.164-.274-1.355-2.446-1.446-2.49-.644-1.032-.17-.619a2.97 2.97 0 01-.104-.729L6.283.134 6.696 0l.996.134.42.364.62 1.414 1.002 2.229 1.555 3.03.456.898.243.832.091.255h.158V9.01l.128-1.706.237-2.095.23-2.695.08-.76.376-.91.747-.492.584.28.48.685-.067.444-.286 1.851-.559 2.903-.364 1.942h.212l.243-.242.985-1.306 1.652-2.064.73-.82.85-.904.547-.431h1.033l.76 1.129-.34 1.166-1.064 1.347-.881 1.142-1.264 1.7-.79 1.36.073.11.188-.02 2.856-.606 1.543-.28 1.841-.315.833.388.091.395-.328.807-1.969.486-2.309.462-3.439.813-.042.03.049.061 1.549.146.662.036h1.622l3.02.225.79.522.474.638-.079.485-1.215.62-1.64-.389-3.829-.91-1.312-.329h-.182v.11l1.093 1.068 2.006 1.81 2.509 2.33.127.578-.322.455-.34-.049-2.205-1.657-.851-.747-1.926-1.62h-.128v.17l.444.649 2.345 3.521.122 1.08-.17.353-.608.213-.668-.122-1.374-1.925-1.415-2.167-1.143-1.943-.14.08-.674 7.254-.316.37-.729.28-.607-.461-.322-.747.322-1.476.389-1.924.315-1.53.286-1.9.17-.632-.012-.042-.14.018-1.434 1.967-2.18 2.945-1.726 1.845-.414.164-.717-.37.067-.662.401-.589 2.388-3.036 1.44-1.882.93-1.086-.006-.158h-.055L4.132 18.56l-1.13.146-.487-.456.061-.746.231-.243 1.908-1.312-.006.006z";
const CODEX = "M9.064 3.344a4.578 4.578 0 012.285-.312c1 .115 1.891.54 2.673 1.275.01.01.024.017.037.021a.09.09 0 00.043 0 4.55 4.55 0 013.046.275l.047.022.116.057a4.581 4.581 0 012.188 2.399c.209.51.313 1.041.315 1.595a4.24 4.24 0 01-.134 1.223.123.123 0 00.03.115c.594.607.988 1.33 1.183 2.17.289 1.425-.007 2.71-.887 3.854l-.136.166a4.548 4.548 0 01-2.201 1.388.123.123 0 00-.081.076c-.191.551-.383 1.023-.74 1.494-.9 1.187-2.222 1.846-3.711 1.838-1.187-.006-2.239-.44-3.157-1.302a.107.107 0 00-.105-.024c-.388.125-.78.143-1.204.138a4.441 4.441 0 01-1.945-.466 4.544 4.544 0 01-1.61-1.335c-.152-.202-.303-.392-.414-.617a5.81 5.81 0 01-.37-.961 4.582 4.582 0 01-.014-2.298.124.124 0 00.006-.056.085.085 0 00-.027-.048 4.467 4.467 0 01-1.034-1.651 3.896 3.896 0 01-.251-1.192 5.189 5.189 0 01.141-1.6c.337-1.112.982-1.985 1.933-2.618.212-.141.413-.251.601-.33.215-.089.43-.164.646-.227a.098.098 0 00.065-.066 4.51 4.51 0 01.829-1.615 4.535 4.535 0 011.837-1.388zm3.482 10.565a.637.637 0 000 1.272h3.636a.637.637 0 100-1.272h-3.636zM8.462 9.23a.637.637 0 00-1.106.631l1.272 2.224-1.266 2.136a.636.636 0 101.095.649l1.454-2.455a.636.636 0 00.005-.64L8.462 9.23z";

export function AgentGlyph({ agent, className = "" }: { agent: Glyph; className?: string }) {
  const box = `inline-flex size-4 flex-none items-center justify-center ${className}`;
  const id = useId();
  if (agent === "claude")
    return (
      <span className={box} aria-hidden>
        <svg viewBox="0 0 24 24" className="size-3.5">
          <path d={CLAUDE} fill="var(--app-claude)" />
        </svg>
      </span>
    );
  if (agent === "codex")
    return (
      <span className={box} aria-hidden>
        <svg viewBox="0.75 0.75 22.5 22.5" className="size-3.5">
          <defs>
            <linearGradient id={id} gradientUnits="userSpaceOnUse" x1="12" x2="12" y1="3" y2="21">
              <stop stopColor="var(--app-codex-1)" />
              <stop offset=".5" stopColor="var(--app-codex-2)" />
              <stop offset="1" stopColor="var(--app-codex-3)" />
            </linearGradient>
          </defs>
          <path d={CODEX} fill={`url(#${id})`} />
        </svg>
      </span>
    );
  if (agent === "pi")
    return (
      <span className={box} aria-hidden>
        <svg viewBox="-3.385 -3.385 30.769 30.769" className="size-3.5" fill="currentColor">
          <path d="M0 0v24h6v-6h6v-6H6V6h6v6h6V0Zm18 12v12h6V12Z" />
        </svg>
      </span>
    );
  return (
    <span className={box} aria-hidden>
      <svg
        viewBox="0 0 16 16"
        className="size-4"
        fill="none"
        stroke="currentColor"
        strokeWidth={1.5}
        strokeLinecap="round"
        strokeLinejoin="round"
      >
        <rect x="1.75" y="2.75" width="12.5" height="10.5" rx="2.25" />
        <path d="m4.75 6.25 2 1.75-2 1.75M8.5 10.25h2.75" />
      </svg>
    </span>
  );
}
