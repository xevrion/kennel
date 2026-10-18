"use client";

import { useSeen } from "@/lib/use-visible";
import "./odometer.css";

const s = { on: "ko-on", col: "ko-col", strip: "ko-strip", unit: "ko-unit" };

// A number that rolls in like an odometer, once, the first time the row is
// seen (DESIGN.md, "08 Numbers"). Screen readers get the plain value.

const STAGGER = 60;

export function Odometer({ value, unit, delay = 0 }: { value: string; unit?: string; delay?: number }) {
  const [ref, seen] = useSeen<HTMLSpanElement>("0px 0px -10% 0px");
  const chars = [...value];
  return (
    <span ref={ref} className={`inline-flex items-baseline ${seen ? s.on : ""}`}>
      <span className="sr-only">
        {value} {unit}
      </span>
      <span aria-hidden className="inline-flex">
        {chars.map((c, i) => {
          const digit = /\d/.test(c) ? Number(c) : null;
          const strip = digit === null ? [c] : Array.from({ length: digit + 1 }, (_, n) => String(n));
          return (
            <span key={i} className={s.col} style={{ "--d": `${delay + i * STAGGER}ms` } as React.CSSProperties}>
              <span className={s.strip} style={{ "--to": strip.length - 1, "--d": `${delay + i * STAGGER}ms` } as React.CSSProperties}>
                {strip.map((d, n) => (
                  <span key={n}>{d}</span>
                ))}
              </span>
            </span>
          );
        })}
      </span>
      {unit && (
        <span
          aria-hidden
          className={`${s.unit} ml-[0.3em] text-[0.36em] tracking-normal text-smoke`}
          style={{ "--d": `${delay + chars.length * STAGGER + 360}ms` } as React.CSSProperties}
        >
          {unit}
        </span>
      )}
    </span>
  );
}
