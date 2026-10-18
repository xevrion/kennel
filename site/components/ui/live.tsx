"use client";

import { useVisible } from "@/lib/use-visible";

// Wrap anything with CSS loops (spinners, halos, carets) in <Live>: while it
// is off screen or the tab is in the background, every animation inside is
// paused (globals.css, [data-live="off"]). Pass a render function to also
// get the flag for JS loops: <Live>{(on) => <Demo playing={on} />}</Live>.
export function Live({
  children,
  className,
  as: Tag = "div",
}: {
  children: React.ReactNode | ((on: boolean) => React.ReactNode);
  className?: string;
  as?: "div" | "section" | "span";
}) {
  const [ref, on] = useVisible<HTMLDivElement>("80px");
  return (
    <Tag ref={ref} className={className} data-live={on ? "on" : "off"}>
      {typeof children === "function" ? children(on) : children}
    </Tag>
  );
}
