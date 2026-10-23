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

// A CLI's mark, MARK px square in the plane it is laid in: the glyphs the
// app draws for claude, codex and the shells (ui/marks.tsx), a star for
// gemini (the mark kennel gives its preset), and a plus for the open slot.
// Drawn here as paths, since a nested <svg> would take the page's width.
const MARK = 20;
const S = 15;
const MARKS: Record<string, string> = {
  claude: "M7 1.5v11M2.24 4.25l9.52 5.5M2.24 9.75l9.52-5.5",
  codex: "M7 1.75 12.25 7 7 12.25 1.75 7z",
  gemini: "M7 1.6l1.6 3.4 3.7.5-2.7 2.6.7 3.7L7 10l-3.3 1.8.7-3.7-2.7-2.6 3.7-.5z",
  bash: "M7 1.25v11.5M9.75 4.1C9.5 3.2 8.4 2.75 7 2.75c-1.6 0-2.75.75-2.75 2S5.4 6.5 7 7s2.75 1 2.75 2.25S8.6 11.25 7 11.25c-1.45 0-2.55-.5-2.8-1.4",
  any: "M7 2.5v9M2.5 7h9",
};
function Mark({ name }: { name: string }) {
  return (
    <g transform={`scale(${MARK / 14})`} fill="none" stroke="currentColor" strokeWidth={1.5} strokeLinejoin="round" strokeLinecap="round">
      <path d={MARKS[name]} />
    </g>
  );
}
