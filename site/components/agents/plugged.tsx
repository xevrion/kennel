"use client";

import { useEffect, useRef } from "react";
import { Box, Iso, LINE, onFront, onTop, poly } from "@/components/ui/iso";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";

// kennel's window floating over the CLIs it runs: each pane on its top is a
// tab, wired straight down to a real CLI on the floor, bytes running up the
// wire. The fifth pane is empty and its CLI dashed: any other command fits.
// The SVG's own animations (SMIL) run only while it is on screen, and not
// at all with reduced motion.

const CLIS = ["claude", "codex", "gemini", "bash"];
const PANES = 5;
const W = 4.85; // a pane and its gap
const X0 = 0.5;
const BOARD: [number, number] = [X0 + PANES * W - 0.35 + 0.5, 9]; // far x, front y
const TOP = 4.6;

// Each pane's terminal: line lengths, as the app's panes read at a glance.
const LINES = [
  [2.2, 3.4, 1.6, 2.8],
  [3.1, 1.9, 3.5, 2.2],
  [1.8, 3.2, 2.6, 3.4],
  [2.9, 2.1, 3.3, 1.5],
];

export function Plugged({ className = "" }: { className?: string }) {
  const [ref, on] = useVisible<SVGSVGElement>();
  const reduce = usePrefersReducedMotion();
  const svg = useRef<SVGSVGElement | null>(null);
  const live = on && !reduce;

  useEffect(() => {
    if (live) svg.current?.unpauseAnimations();
    else svg.current?.pauseAnimations();
  }, [live]);

  const setRef = (el: SVGSVGElement | null) => {
    svg.current = el;
    ref.current = el;
  };

  return (
    <Iso
      svgRef={setRef}
      viewBox="-200 -85 530 395"
      label="kennel's window with five tabs. Four are wired to claude, codex, gemini and bash below, each the real program; the fifth is an open slot for any other command."
      className={className}
    >
      {/* Where the window stands: its footprint and the drops to the floor. */}
      <g stroke={LINE} strokeDasharray="4 4" strokeOpacity={0.7}>
        <polygon points={poly([0, 0, 0], [BOARD[0], 0, 0], [BOARD[0], BOARD[1], 0], [0, BOARD[1], 0])} />
        <polyline points={poly([0, BOARD[1], 4], [0, BOARD[1], 0])} />
        <polyline points={poly([BOARD[0], BOARD[1], 4], [BOARD[0], BOARD[1], 0])} />
        <polyline points={poly([BOARD[0], 0, 4], [BOARD[0], 0, 0])} />
      </g>

      {/* The window. */}
      <Box from={[0, 0, 4]} to={[BOARD[0], BOARD[1], TOP]} />
      <polyline points={poly([0.3, 1.3, TOP], [BOARD[0] - 0.3, 1.3, TOP])} stroke={LINE} />
      <text
        transform={onTop(0.6, 1.0, TOP)}
        className="fill-ash font-mono"
        fontSize={8}
        stroke="none"
      >
        kennel
      </text>

      {Array.from({ length: PANES }, (_, i) => {
        const x0 = X0 + i * W;
        const x1 = x0 + 4.5;
        const empty = i >= CLIS.length;
        return (
          <g key={i}>
            <polygon
              points={poly([x0, 1.8, TOP], [x1, 1.8, TOP], [x1, 8.4, TOP], [x0, 8.4, TOP])}
              stroke={LINE}
              strokeDasharray={empty ? "4 4" : undefined}
            />
            {!empty &&
              LINES[i].map((len, j) => {
                const y = 3 + j * 1.25;
                // Each line types itself out in turn, holds, and clears,
                // every pane a beat behind the one before.
                const a = 0.08 + j * 0.13;
                return (
                  <polyline
                    key={j}
                    points={poly([x0 + 0.7, y, TOP], [x0 + 0.7 + len, y, TOP])}
                    pathLength={1}
                    strokeDasharray="1 1"
                    strokeDashoffset={0}
                    stroke="var(--foreground)"
                    strokeOpacity={j === 0 ? 0.9 : 0.5}
                    strokeWidth={1.5}
                    strokeLinecap="round"
                  >
                    {!reduce && (
                      <animate
                        attributeName="stroke-dashoffset"
                        values="1;1;0;0;1"
                        keyTimes={`0;${a.toFixed(2)};${(a + 0.1).toFixed(2)};0.9;1`}
                        dur="7s"
                        begin={`${-i * 1.6}s`}
                        repeatCount="indefinite"
                      />
                    )}
                  </polyline>
                );
              })}
          </g>
        );
      })}

      {/* The wires, from each CLI up into its pane. */}
      {Array.from({ length: PANES }, (_, i) => {
        const cx = X0 + i * W + 2.25;
        const empty = i >= CLIS.length;
        const wire = poly([cx, 12, 1.3], [cx, 10.6, 1.3], [cx, 10.6, 4.3], [cx, BOARD[1], 4.3]);
        return (
          <g key={i} strokeLinejoin="round">
            <polyline points={wire} stroke={LINE} strokeDasharray={empty ? "4 4" : undefined} />
            {!empty && (
              <polyline points={wire} stroke="var(--foreground)" strokeWidth={1.5} strokeDasharray="3 9" strokeLinecap="round">
                {!reduce && (
                  <animate attributeName="stroke-dashoffset" values="0;-12" dur="0.8s" repeatCount="indefinite" />
                )}
              </polyline>
            )}
          </g>
        );
      })}

      {/* The CLIs, as they ship. */}
      {Array.from({ length: PANES }, (_, i) => {
        const cx = X0 + i * W + 2.25;
        const empty = i >= CLIS.length;
        return (
          <g key={i}>
            <Box from={[cx - 1.8, 12, 0]} to={[cx + 1.8, 15.4, 2.4]} dashed={empty} />
            <text
              transform={onFront(cx, 15.4, 0.85)}
              textAnchor="middle"
              className={`font-mono ${empty ? "fill-smoke" : "fill-chalk"}`}
              fontSize={9.5}
              stroke="none"
            >
              {empty ? "any cli" : CLIS[i]}
            </text>
            {/* Its mark, lying on the block's top, as kennel draws it. */}
            <g
              transform={onTop(cx - MARK / S / 2, 12 + 1.7 - MARK / S / 2, 2.4)}
              className={empty ? "text-smoke" : "text-chalk"}
              stroke="none"
            >
              <Mark name={empty ? "any" : CLIS[i]} />
            </g>
          </g>
        );
      })}
    </Iso>
  );
}

// Each CLI's logo, MARK px across in the plane it is laid in, in the
// drawing's one colour. Paths from Wikimedia Commons: Claude_AI_symbol.svg,
// OpenAI_logo_2025_(symbol).svg (codex), Google-gemini-icon.svg and
// Bash_Logo_black_and_white_icon_only.svg. The open slot gets a plus.
const MARK = 22;
const S = 15;
type Logo = { box: [number, number, number, number]; d: string };
const LOGOS: Record<string, Logo> = {
  claude: { box: [0, 0, 100, 100], d: "m19.6 66.5 19.7-11 .3-1-.3-.5h-1l-3.3-.2-11.2-.3L14 53l-9.5-.5-2.4-.5L0 49l.2-1.5 2-1.3 2.9.2 6.3.5 9.5.6 6.9.4L38 49.1h1.6l.2-.7-.5-.4-.4-.4L29 41l-10.6-7-5.6-4.1-3-2-1.5-2-.6-4.2 2.7-3 3.7.3.9.2 3.7 2.9 8 6.1L37 36l1.5 1.2.6-.4.1-.3-.7-1.1L33 25l-6-10.4-2.7-4.3-.7-2.6c-.3-1-.4-2-.4-3l3-4.2L28 0l4.2.6L33.8 2l2.6 6 4.1 9.3L47 29.9l2 3.8 1 3.4.3 1h.7v-.5l.5-7.2 1-8.7 1-11.2.3-3.2 1.6-3.8 3-2L61 2.6l2 2.9-.3 1.8-1.1 7.7L59 27.1l-1.5 8.2h.9l1-1.1 4.1-5.4 6.9-8.6 3-3.5L77 13l2.3-1.8h4.3l3.1 4.7-1.4 4.9-4.4 5.6-3.7 4.7-5.3 7.1-3.2 5.7.3.4h.7l12-2.6 6.4-1.1 7.6-1.3 3.5 1.6.4 1.6-1.4 3.4-8.2 2-9.6 2-14.3 3.3-.2.1.2.3 6.4.6 2.8.2h6.8l12.6 1 3.3 2 1.9 2.7-.3 2-5.1 2.6-6.8-1.6-16-3.8-5.4-1.3h-.8v.4l4.6 4.5 8.3 7.5L89 80.1l.5 2.4-1.3 2-1.4-.2-9.2-7-3.6-3-8-6.8h-.5v.7l1.8 2.7 9.8 14.7.5 4.5-.7 1.4-2.6 1-2.7-.6-5.8-8-6-9-4.7-8.2-.5.4-2.9 30.2-1.3 1.5-3 1.2-2.5-2-1.4-3 1.4-6.2 1.6-8 1.3-6.4 1.2-7.9.7-2.6v-.2H49L43 72l-9 12.3-7.2 7.6-1.7.7-3-1.5.3-2.8L24 86l10-12.8 6-7.9 4-4.6-.1-.5h-.3L17.2 77.4l-4.7.6-2-2 .2-3 1-1 8-5.5Z" },
  codex: { box: [1.68, 1.75, 16.65, 16.5], d: "M11.248 18.25q-.825 0-1.568-.314a4.3 4.3 0 0 1-1.32-.874 4 4 0 0 1-1.304.214 4 4 0 0 1-2.046-.544 4.27 4.27 0 0 1-1.518-1.485 4 4 0 0 1-.56-2.095q0-.48.131-1.04A4.4 4.4 0 0 1 2.04 10.71a4.07 4.07 0 0 1 .017-3.4 4.2 4.2 0 0 1 1.056-1.418 3.8 3.8 0 0 1 1.6-.842 3.9 3.9 0 0 1 .76-1.683q.593-.759 1.451-1.188a4.04 4.04 0 0 1 1.832-.429q.825 0 1.567.313.742.314 1.32.875a4 4 0 0 1 1.304-.215q1.106 0 2.046.545a4.14 4.14 0 0 1 1.501 1.485q.578.941.578 2.095 0 .48-.132 1.04.66.61 1.023 1.419.363.792.363 1.666 0 .892-.38 1.717a4.3 4.3 0 0 1-1.072 1.435 3.8 3.8 0 0 1-1.584.825 3.8 3.8 0 0 1-.775 1.683 4.06 4.06 0 0 1-1.436 1.188 4.04 4.04 0 0 1-1.832.429m-4.076-2.062q.825 0 1.435-.347l3.103-1.782a.36.36 0 0 0 .164-.313v-1.42L7.881 14.62a.67.67 0 0 1-.726 0l-3.118-1.798a.5.5 0 0 1-.017.115v.198q0 .841.396 1.551.413.693 1.139 1.089a3.2 3.2 0 0 0 1.617.412m.165-2.69a.4.4 0 0 0 .181.05q.083 0 .165-.05l1.238-.71-3.977-2.31a.7.7 0 0 1-.363-.643v-3.58q-.825.362-1.32 1.122a2.9 2.9 0 0 0-.495 1.65q0 .809.413 1.55.412.743 1.072 1.123zm3.91 3.663q.875 0 1.585-.396a2.96 2.96 0 0 0 1.534-2.64v-3.564a.32.32 0 0 0-.165-.297l-1.254-.726v4.604a.7.7 0 0 1-.363.643l-3.119 1.799a3 3 0 0 0 1.783.577m.627-6.039V8.878L10.01 7.822 8.129 8.878v2.244l1.881 1.056zM7.057 5.859a.7.7 0 0 1 .363-.644l3.119-1.798a3 3 0 0 0-1.782-.578q-.874 0-1.584.396A2.96 2.96 0 0 0 6.05 4.324a3.07 3.07 0 0 0-.396 1.551v3.547q0 .199.165.314l1.237.726zm8.383 7.887q.825-.364 1.303-1.123.495-.758.495-1.65a3.15 3.15 0 0 0-.412-1.55q-.413-.743-1.073-1.123l-3.086-1.782q-.099-.065-.181-.049a.3.3 0 0 0-.165.05l-1.238.692 3.993 2.327a.6.6 0 0 1 .264.264.64.64 0 0 1 .1.363zm-3.317-8.382a.63.63 0 0 1 .726 0l3.135 1.831v-.297q0-.792-.396-1.501a2.86 2.86 0 0 0-1.105-1.155q-.71-.43-1.65-.43-.825 0-1.436.347L8.294 5.941a.36.36 0 0 0-.165.314v1.418z" },
  gemini: { box: [0, 0, 16, 16], d: "M16 8.016A8.522 8.522 0 008.016 16h-.032A8.521 8.521 0 000 8.016v-.032A8.521 8.521 0 007.984 0h.032A8.522 8.522 0 0016 7.984v.032z" },
  bash: { box: [0, 0, 79.37, 90.71], d: "M73.85,18.52l-28.64-17a10.79,10.79,0,0,0-11,0l-28.64,17A11.42,11.42,0,0,0,0,28.36v34a11.42,11.42,0,0,0,5.52,9.84l28.64,17a10.79,10.79,0,0,0,11,0l28.64-17a11.42,11.42,0,0,0,5.52-9.84v-34A11.42,11.42,0,0,0,73.85,18.52ZM51.67,71.61l0,2.44a0.9,0.9,0,0,1-.42.75l-1.45.83c-0.23.12-.42,0-0.42-0.32l0-2.4a4.71,4.71,0,0,1-3.3.32,0.44,0.44,0,0,1-.16-0.54l0.52-2.21A0.92,0.92,0,0,1,46.73,70a0.58,0.58,0,0,1,.14-0.1,0.29,0.29,0,0,1,.23,0,4,4,0,0,0,3-.38,4,4,0,0,0,2.24-3.43c0-1.24-.68-1.76-2.32-1.77-2.08,0-4-.4-4.05-3.47a8.89,8.89,0,0,1,3.36-6.8l0-2.47a0.89,0.89,0,0,1,.42-0.76l1.4-.89c0.23-.12.42,0,0.42,0.33l0,2.47a4.56,4.56,0,0,1,2.74-.33,0.44,0.44,0,0,1,.18.57L54,55.16a0.94,0.94,0,0,1-.25.44,0.58,0.58,0,0,1-.14.11,0.33,0.33,0,0,1-.21,0,3.63,3.63,0,0,0-2.64.43,3.32,3.32,0,0,0-2,2.94c0,1.12.59,1.46,2.57,1.5,2.65,0,3.79,1.2,3.82,3.86A9.48,9.48,0,0,1,51.67,71.61Zm15-4.11a0.57,0.57,0,0,1-.22.55l-7.24,4.4a0.21,0.21,0,0,1-.34-0.21V70.37a0.52,0.52,0,0,1,.33-0.46l7.13-4.27a0.21,0.21,0,0,1,.34.21V67.5Zm5-41.81L44.57,42.43c-3.38,2-5.87,4.19-5.87,8.26V84.07c0,2.44,1,4,2.5,4.48a8.77,8.77,0,0,1-1.5.15,8.87,8.87,0,0,1-4.52-1.25l-28.64-17A9.42,9.42,0,0,1,2,62.36v-34a9.42,9.42,0,0,1,4.54-8.1l28.64-17a8.83,8.83,0,0,1,9,0l28.64,17a9.36,9.36,0,0,1,4.4,6.55C76.29,24.79,74.15,24.23,71.66,25.69Z" },
};
function Mark({ name }: { name: string }) {
  const logo = LOGOS[name];
  if (!logo) {
    return (
      <g transform={`scale(${MARK / 14})`} fill="none" stroke="currentColor" strokeWidth={1.5} strokeLinecap="round">
        <path d="M7 2.5v9M2.5 7h9" />
      </g>
    );
  }
  // Fitted into a MARK square, centred.
  const [x, y, w, h] = logo.box;
  const k = MARK / Math.max(w, h);
  return (
    <g transform={`translate(${(MARK - w * k) / 2} ${(MARK - h * k) / 2}) scale(${k}) translate(${-x} ${-y})`} fill="currentColor" stroke="none">
      <path d={logo.d} />
    </g>
  );
}
