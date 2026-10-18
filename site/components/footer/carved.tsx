"use client";

import { useEffect, useRef } from "react";
import { useSeen } from "@/lib/use-visible";
import "./carved.css";

// "kennel" carved out of the night wall: each letter drawn on the wall's own
// pane grid (12 x 9 panes on a 20 x 17 pitch) with strokes two panes thick,
// a handful of panes lit in lamplight, and the full stop one porchlight pane
// at twice the size. The pointer lights the panes near it and each goes back
// to sleep on its own, so nothing runs once you stop: no loop, only a
// timeout per light.

const GLYPHS: Record<string, string[]> = {
  k: [
    "##......",
    "##......",
    "##......",
    "##......",
    "##....##",
    "##...###",
    "##..###.",
    "##.###..",
    "#####...",
    "#####...",
    "##.###..",
    "##..###.",
    "##...###",
    "##....##",
  ],
  e: [
    "........",
    "........",
    "........",
    "........",
    "..####..",
    ".######.",
    "###..###",
    "##....##",
    "########",
    "########",
    "##......",
    "###.....",
    ".#######",
    "..######",
  ],
  n: [
    "........",
    "........",
    "........",
    "........",
    "######..",
    "#######.",
    "##...###",
    "##....##",
    "##....##",
    "##....##",
    "##....##",
    "##....##",
    "##....##",
    "##....##",
  ],
  l: ["##", "##", "##", "##", "##", "##", "##", "##", "##", "##", "##", "##", "##", "##"],
};
const WORD = ["k", "e", "n", "n", "e", "l"];
const GAP = 2; // columns between letters

const W = 12;
const H = 9;
const PX = 20;
const PY = 17;
const ROWS = 14;

type Pane = { x: number; y: number };

const PANES: Pane[] = [];
let COLS = 0;
for (const ch of WORD) {
  const g = GLYPHS[ch];
  for (let r = 0; r < ROWS; r++)
    for (let c = 0; c < g[r].length; c++) if (g[r][c] === "#") PANES.push({ x: (COLS + c) * PX, y: r * PY });
  COLS += g[0].length + GAP;
}

// The porch dot: one pane at twice the size, sitting on the baseline.
const DOT = { x: COLS * PX, y: (ROWS - 2) * PY, w: PX + W, h: PY + H };

const VIEW_W = DOT.x + DOT.w;
const VIEW_H = ROWS * PY - (PY - H);
// The word stands on the bottom edge of the page, whole: a porch dot cut in
// half read as a mistake, not a bleed.
const SHOWN_H = VIEW_H;

// The panes that are on when you arrive: a few, spread out. Fixed, so the
// server and the client draw the same thing.
const ORDER = [3, 41, 88, 130, 176, 214, 251, 300].filter((i) => i < PANES.length);
const LIT = new Set(ORDER);

const REACH = 34; // view units around the pointer that light up

export function CarvedWordmark() {
  const [ref, seen] = useSeen<HTMLDivElement>("0px 0px -5% 0px");
  const svg = useRef<SVGSVGElement>(null);
  const lights = useRef<(SVGRectElement | null)[]>([]);
  const timers = useRef(new Map<number, ReturnType<typeof setTimeout>>());

  useEffect(() => {
    const t = timers.current;
    return () => t.forEach(clearTimeout);
  }, []);

  const lightNear = (e: React.PointerEvent) => {
    const box = svg.current?.getBoundingClientRect();
    if (!box) return;
    const x = ((e.clientX - box.left) / box.width) * VIEW_W;
    const y = ((e.clientY - box.top) / box.height) * VIEW_H;
    PANES.forEach((p, i) => {
      if (LIT.has(i)) return;
      const dx = p.x + W / 2 - x;
      const dy = p.y + H / 2 - y;
      if (dx * dx + dy * dy > REACH * REACH) return;
      const el = lights.current[i];
      if (!el) return;
      el.setAttribute("data-on", "");
      clearTimeout(timers.current.get(i));
      timers.current.set(
        i,
        setTimeout(
          () => {
            el.removeAttribute("data-on");
            timers.current.delete(i);
          },
          300 + ((i * 97) % 5) * 80,
        ),
      );
    });
  };

  return (
    // At most 1x, so its panes are the wall's panes pixel for pixel, with
    // crisp 1px outlines; on the content's left edge, like the text above.
    <div
      ref={ref}
      className="relative w-full overflow-hidden"
      style={{ aspectRatio: `${VIEW_W} / ${SHOWN_H}`, maxWidth: VIEW_W }}
    >
      <svg
        ref={svg}
        viewBox={`0 0 ${VIEW_W} ${VIEW_H}`}
        className="block w-full touch-pan-y"
        onPointerMove={lightNear}
        onPointerDown={lightNear}
        aria-hidden
      >
        <g fill="var(--chalk)" fillOpacity={0.13} stroke="var(--chalk)" strokeOpacity={0.16} strokeWidth={1}>
          {PANES.map((p, i) => (
            <rect key={i} x={p.x + 0.5} y={p.y + 0.5} width={W - 1} height={H - 1} rx={2} vectorEffect="non-scaling-stroke" />
          ))}
        </g>
        <g fill="var(--lamp)">
          {PANES.map((p, i) => {
            const lit = LIT.has(i);
            return (
              <rect
                key={i}
                ref={(el) => {
                  lights.current[i] = el;
                }}
                className="kc-light"
                data-on={seen && lit ? "" : undefined}
                // The first lights come on one after another; the pointer's at once.
                style={{ "--d": `${lit ? 200 + ORDER.indexOf(i) * 90 : 0}ms` } as React.CSSProperties}
                x={p.x}
                y={p.y}
                width={W}
                height={H}
                rx={2}
              />
            );
          })}
        </g>
        <rect
          className="kc-light"
          data-on={seen ? "" : undefined}
          style={{ "--d": "1000ms" } as React.CSSProperties}
          x={DOT.x}
          y={DOT.y}
          width={DOT.w}
          height={DOT.h}
          rx={4}
          fill="var(--porch)"
        />
      </svg>
    </div>
  );
}
