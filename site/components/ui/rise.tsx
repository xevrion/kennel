"use client";

import { Fragment } from "react";
import { useSeen } from "@/lib/use-visible";

// Entrances. Kept to two, used sparingly (DESIGN.md, "Motion"):
//   <RiseLines>  a heading whose lines rise out of their own clip, once
//   <Reveal>     a demo or block lifting 14px into place, once
// Both wait until they scroll into view. Reduced motion turns them into
// short fades (globals.css).
//
// A line that is an element (not a plain string) needs a key, because a
// server component hands the array across to this client one:
//   lines={["Your agents,", <Fragment key="3">you left them<PorchDot /></Fragment>]}

type Tag = "h1" | "h2" | "h3" | "p" | "div";

export function RiseLines({
  lines,
  as: As = "h2",
  className = "",
  delay = 0,
  now = false,
}: {
  lines: React.ReactNode[];
  as?: Tag;
  className?: string;
  /** ms before the first line. */
  delay?: number;
  /** Play on load instead of on scroll (for the hero, so it never waits on JS). */
  now?: boolean;
}) {
  const [ref, seen] = useSeen<HTMLHeadingElement>();
  return (
    <As
      ref={ref as React.Ref<HTMLHeadingElement>}
      className={`${className} ${now ? "rise-now" : seen ? "risen" : ""}`}
      style={{ "--d": `${delay}ms` } as React.CSSProperties}
    >
      {/* The space keeps the lines apart for anything that reads the text,
          not the layout: crawlers, link previews, copy and paste. */}
      {lines.map((line, i) => (
        <Fragment key={i}>
          {i > 0 && " "}
          <span className="rise-line" style={{ "--i": i } as React.CSSProperties}>
            <span>{line}</span>
          </span>
        </Fragment>
      ))}
    </As>
  );
}

export function Reveal({
  children,
  className = "",
  delay = 0,
}: {
  children: React.ReactNode;
  className?: string;
  delay?: number;
}) {
  const [ref, seen] = useSeen<HTMLDivElement>();
  return (
    <div
      ref={ref}
      className={`reveal ${seen ? "risen" : ""} ${className}`}
      style={{ "--d": `${delay}ms` } as React.CSSProperties}
    >
      {children}
    </div>
  );
}
