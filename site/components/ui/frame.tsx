"use client";

import { useEffect, useRef } from "react";
import { getActiveSection, setActiveSection, useActiveSection } from "@/lib/active-section";
import { Keys } from "./keys";

// The page frame (DESIGN.md, "Frame"): two hairline rails run the length of
// the page at the edges of the content column, and every section opens with
// a full-width rule. Where a rule crosses a rail sits a small mark: a hollow
// ring (asleep) that lights up while that section is the one you're reading.
// Under the rule, the section is labelled the way the app labels a tab:
// mark, number, name, and its key on the right.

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
      <div className="absolute inset-y-0 w-px bg-rule" style={{ left: RAIL }} />
      <div className="absolute inset-y-0 w-px bg-rule" style={{ right: RAIL }} />
    </div>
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
  index,
  name,
  keys,
  waiting = false,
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
  /** Porchlight mark instead of a lamp: only the install section. */
  waiting?: boolean;
  className?: string;
  children: React.ReactNode;
}) {
  const ref = useRef<HTMLElement>(null);
  const active = useActiveSection() === id;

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
      {/* clip-x: on a phone the rail sits 10 px from the edge, and a
          waiting mark's halo would widen the page. */}
      <div aria-hidden className="relative h-px overflow-x-clip bg-rule">
        <span className="absolute top-0 -translate-x-1/2 -translate-y-1/2" style={{ left: RAIL }}>
          <LitMark lit={active} waiting={waiting} />
        </span>
        <span className="absolute top-0 translate-x-1/2 -translate-y-1/2" style={{ right: RAIL }}>
          <LitMark lit={active} waiting={waiting} />
        </span>
      </div>
      <Wrap className="flex h-12 items-center gap-3">
        <p id={`${id}-label`} className="t-label flex items-center gap-2.5">
          <span className="text-smoke tabular-nums">{index}</span>
          <span className={`transition-colors duration-(--dur-wake) ${active ? "text-chalk" : "text-ash"}`}>{name}</span>
        </p>
        {/* The section's key, for keyboards only: a touch screen has none. */}
        {keys && (
          <span className="ml-auto pointer-coarse:hidden">
            <Keys keys={keys} />
          </span>
        )}
      </Wrap>
      {children}
    </section>
  );
}
