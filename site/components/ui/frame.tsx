"use client";

import { useEffect, useRef } from "react";
import { getActiveSection, setActiveSection } from "@/lib/active-section";
import { RAILS_WIDE } from "@/lib/rails";
import { GLOWS } from "@/lib/glows";
import { Glow } from "./glow";

// The page frame (DESIGN.md, "Frame"): two dashed rails run the length of
// the page at the edges of the content column, and every section opens with
// a full-width band of stripes between dashed lines.

export const RAIL = "max(10px, calc(50% - 616px))";

export function Wrap({ children, className = "" }: { children: React.ReactNode; className?: string }) {
  return <div className={`mx-auto w-full max-w-[1232px] px-5 sm:px-8 ${className}`}>{children}</div>;
}

export function Rails() {
  return (
    <div
      aria-hidden
      className="pointer-events-none absolute inset-0 -z-[1]"
      style={{ maskImage: "linear-gradient(to bottom, transparent 0, black 240px)" }}
    >
      <Dashes vertical className="absolute inset-y-0" style={{ left: RAIL }} />
      <Dashes vertical className="absolute inset-y-0" style={{ right: RAIL }} />
    </div>
  );
}

// The gap between sections: a band of hairline stripes at 45 degrees
// between two dashed lines, as wide as the content. The stripes are fixed to the viewport, so every
// band's stripes line up as you scroll.
const HATCH = (c: string) => `repeating-linear-gradient(315deg, ${c} 0, ${c} 1px, transparent 0, transparent 50%)`;

export function Stripes({ seed }: { seed?: string }) {
  return (
    // Rail to rail, like the content (RAIL: 10 px from the edge, or the
    // 1232 px column's edge).
    <div aria-hidden className={RAILS_WIDE}>
      <Dashes />
      <div
        className="relative h-8 sm:h-10"
        style={{ backgroundImage: HATCH("color-mix(in oklab, var(--foreground) 11%, transparent)"), backgroundSize: "10px 10px" }}
      >
        {/* The section's light, held still, seen only through the hatch's
            lines. In the dark only: on paper the hatch stays plain graphite,
            and a hidden field is never drawn. */}
        {seed && GLOWS[seed] && (
          <div
            className="absolute inset-0 hidden mix-blend-screen dark:block"
            style={{ maskImage: HATCH("black"), maskSize: "10px 10px", WebkitMaskImage: HATCH("black"), WebkitMaskSize: "10px 10px" }}
          >
            <Glow seed={seed} span={3} still />
          </div>
        )}
      </div>
      <Dashes />
    </div>
  );
}

// A hairline drawn as long dashes in SVG, so the dashes stay crisp and
// evenly spaced at any length.
export function Dashes({
  vertical = false,
  color = "text-rule",
  className = "",
  style,
}: {
  vertical?: boolean;
  /** The dashes' color class; "" takes the parent's. */
  color?: string;
  className?: string;
  style?: React.CSSProperties;
}) {
  return (
    <svg aria-hidden className={`pointer-events-none block ${color} ${vertical ? "h-full w-px" : "h-px w-full"} ${className}`} style={style}>
      <line
        x1={vertical ? "0.5" : "0"}
        y1={vertical ? "0" : "0.5"}
        x2={vertical ? "0.5" : "100%"}
        y2={vertical ? "100%" : "0.5"}
        stroke="currentColor"
        strokeDasharray="10 6"
      />
    </svg>
  );
}

// A sleeping ring that lights up: hollow smoke ring, then a solid lamplight
// dot. Its meaning on the page: this one is on.
export function LitMark({ lit, waiting = false, size = 9 }: { lit: boolean; waiting?: boolean; size?: number }) {
  if (waiting) {
    return (
      <span aria-hidden className="relative flex flex-none items-center justify-center rounded-full border-[1.5px] border-porch bg-night" style={{ width: size + 1, height: size + 1 }}>
        <span className="size-[3.5px] rounded-full bg-porch" />
        {lit && <span className="halo absolute -inset-[1.5px] rounded-full border border-porch" />}
      </span>
    );
  }
  return (
    <span
      aria-hidden
      className={`relative flex flex-none items-center justify-center rounded-full border-[1.5px] bg-night transition-colors duration-(--dur-wake) ${lit ? "border-lamp" : "border-soot"}`}
      style={{ width: size, height: size }}
    >
      <span
        className="size-full rounded-full bg-lamp transition-[transform,opacity] ease-(--ease-wake)"
        style={{
          transform: lit ? "scale(1)" : "scale(0.2)",
          opacity: lit ? 1 : 0,
          transitionDuration: lit ? "var(--dur-wake)" : "900ms",
        }}
      />
    </span>
  );
}

export function Section({
  id,
  name,
  className = "",
  children,
}: {
  id: string;
  /** Two digits, in page order: "03". */
  index: string;
  /** Lowercase, a word or two: "sessions". */
  name: string;
  /** The app key this section is about ("alt+g"), shown on the right of the label. */
  keys?: string;
  className?: string;
  children: React.ReactNode;
}) {
  const ref = useRef<HTMLElement>(null);

  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    // Leaving the middle of the screen with nothing taking its place (into
    // the footer, or a jump past it) lets go, so the nav never names a
    // section that is off screen.
    const io = new IntersectionObserver(
      ([e]) => {
        if (e.isIntersecting) setActiveSection(id);
        else if (getActiveSection() === id) setActiveSection("");
      },
      { rootMargin: "-45% 0px -50% 0px" },
    );
    io.observe(el);
    return () => io.disconnect();
  }, [id]);

  return (
    <section ref={ref} id={id} aria-labelledby={`${id}-label`} className={`relative scroll-mt-16 ${className}`}>
      <Stripes seed={id} />
      {/* The section's name, for screen readers only: no badge on the page. */}
      <p id={`${id}-label`} className="sr-only">
        {name}
      </p>
      {children}
    </section>
  );
}
