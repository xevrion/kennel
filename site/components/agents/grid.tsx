"use client";

import { Bot, Cpu, Star, Terminal } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Dashes } from "@/components/ui/frame";
import { AgentGlyph } from "@/components/ui/marks";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";

// The CLIs a tab can run, as one band of cells out to the rails, split by
// dashed lines. claude and codex carry their own glyphs, the presets the
// marks kennel draws for them (src/agents.rs: bot unless the preset names
// another), and the shells the shell glyph. Now and then a cell lights, the
// way tabs wake in the sidebar, and under the pointer the grid's lines
// brighten around it.

type Mark = "claude" | "codex" | "shell" | "bot" | "star" | "cpu" | "terminal" | "pi";

const CLIS: { name: string; mark: Mark }[] = [
  { name: "claude", mark: "claude" },
  { name: "codex", mark: "codex" },
  // Ordered so no two bot marks touch, which read as a repeated filler icon.
  { name: "opencode", mark: "bot" },
  { name: "gemini", mark: "star" },
  { name: "grok", mark: "bot" },
  { name: "cursor", mark: "cpu" },
  { name: "copilot", mark: "bot" },
  { name: "aider", mark: "terminal" },
  { name: "kimi", mark: "bot" },
  { name: "agy", mark: "star" },
  { name: "amp", mark: "bot" },
  { name: "pi", mark: "pi" },
  { name: "droid", mark: "bot" },
  { name: "bash", mark: "shell" },
  { name: "devin", mark: "bot" },
  { name: "zsh", mark: "shell" },
  { name: "crush", mark: "bot" },
  { name: "fish", mark: "shell" },
  { name: "qwen", mark: "bot" },
  { name: "goose", mark: "bot" },
  { name: "kilo", mark: "bot" },
];
// The CLIs and the cell for any other, in columns of 11 on a wide screen
// (two rows) and 4 on a narrow one (six rows, the last two cells empty).
const CELLS = CLIS.length + 1;
const WIDE = 11;
const NARROW = 4;

function Glyph({ mark }: { mark: Mark }) {
  if (mark === "claude" || mark === "codex" || mark === "shell" || mark === "pi")
    return <AgentGlyph agent={mark} className="size-[18px]!" />;
  const Icon = { bot: Bot, star: Star, cpu: Cpu, terminal: Terminal }[mark];
  // Same 1.5 px stroke as the drawn glyphs beside them.
  return <Icon aria-hidden className="size-[18px] flex-none" strokeWidth={1.5} absoluteStrokeWidth />;
}

// The grid's inner lines for `cols` columns and `rows` rows.
function Lines({ cols, rows, className = "" }: { cols: number; rows: number; className?: string }) {
  return (
    <div aria-hidden className={`pointer-events-none absolute inset-0 ${className}`}>
      {Array.from({ length: cols - 1 }, (_, i) => (
        <Dashes key={`c${i}`} vertical color="" className="absolute inset-y-0" style={{ left: `${((i + 1) / cols) * 100}%` }} />
      ))}
      {Array.from({ length: rows - 1 }, (_, i) => (
        <Dashes key={`r${i}`} color="" className="absolute inset-x-0" style={{ top: `${((i + 1) / rows) * 100}%` }} />
      ))}
    </div>
  );
}

function AllLines() {
  return (
    <>
      <Lines cols={WIDE} rows={Math.ceil(CELLS / WIDE)} className="max-lg:hidden" />
      <Lines cols={NARROW} rows={Math.ceil(CELLS / NARROW)} className="lg:hidden" />
    </>
  );
}

// One cell lights every so often, never the same one twice running.
function useWake(on: boolean) {
  const [lit, setLit] = useState(-1);
  useEffect(() => {
    if (!on) return;
    const t = setInterval(() => {
      setLit((prev) => {
        let n = prev;
        while (n === prev) n = Math.floor(Math.random() * CLIS.length);
        return n;
      });
    }, 1400);
    return () => clearInterval(t);
  }, [on]);
  return on ? lit : -1;
}

export function AgentGrid() {
  const [ref, on] = useVisible<HTMLDivElement>();
  const reduce = usePrefersReducedMotion();
  const lit = useWake(on && !reduce);
  const glow = useRef<HTMLDivElement>(null);

  // The light under the pointer: a mask on a brighter copy of the lines,
  // moved by a CSS variable so React never renders on pointer moves.
  const move = (e: React.PointerEvent<HTMLDivElement>) => {
    if (e.pointerType !== "mouse" || !glow.current) return;
    const r = e.currentTarget.getBoundingClientRect();
    glow.current.style.setProperty("--x", `${e.clientX - r.left}px`);
    glow.current.style.setProperty("--y", `${e.clientY - r.top}px`);
    glow.current.style.opacity = "1";
  };
  const leave = () => {
    if (glow.current) glow.current.style.opacity = "0";
  };

  return (
    <div ref={ref} onPointerMove={move} onPointerLeave={leave} className="relative">
      <Dashes />
      <div className="relative">
        <div className="text-rule">
          <AllLines />
        </div>
        <div
          ref={glow}
          aria-hidden
          className="pointer-events-none absolute inset-0 text-foreground/45 opacity-0 transition-opacity duration-500"
          style={{
            maskImage: "radial-gradient(160px circle at var(--x) var(--y), black, transparent)",
          }}
        >
          <AllLines />
        </div>
        <ul className="grid grid-cols-4 lg:grid-cols-11">
          {CLIS.map((c, i) => (
            <li
              key={c.name}
              data-lit={i === lit}
              className="group/cell relative flex h-24 flex-col items-center justify-center gap-2.5 text-smoke transition-colors duration-[1200ms] ease-(--ease-ui) hover:text-chalk hover:duration-150 data-[lit=true]:text-chalk data-[lit=true]:duration-300 sm:h-28"
            >
              <span className="transition-transform duration-500 ease-(--ease-wake) group-hover/cell:-translate-y-0.5 group-data-[lit=true]/cell:-translate-y-0.5">
                <Glyph mark={c.mark} />
              </span>
              <span className="font-term text-[12px] text-ash transition-colors duration-[inherit] group-hover/cell:text-chalk group-data-[lit=true]/cell:text-chalk">
                {c.name}
              </span>
            </li>
          ))}
          <li className="flex h-24 flex-col items-center justify-center gap-2.5 text-smoke sm:h-28">
            <svg viewBox="0 0 16 16" aria-hidden className="size-[18px]" fill="none" stroke="currentColor" strokeWidth={1.5} strokeLinecap="round">
              <path d="M8 3v10M3 8h10" />
            </svg>
            <span className="font-term text-[12px]">any other</span>
          </li>
        </ul>
      </div>
      <Dashes />
    </div>
  );
}
