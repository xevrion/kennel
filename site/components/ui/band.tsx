import { Fragment } from "react";
import { RAILS_WIDE } from "@/lib/rails";
import { Dashes } from "./frame";
import { Glow } from "./glow";
import { Keys } from "./keys";
import { Reveal } from "./rise";

// A section as one band between its dashed rules, rail to rail: a column
// on the left with the heading, a short lede and the notes, and the drawing
// beside it. No heading block above it, so the page doesn't spend a
// screen on words before it shows anything.

export function Band({
  side,
  art,
  glow,
  foot,
}: {
  side: React.ReactNode;
  art: React.ReactNode;
  glow?: string;
  /** Rows under the drawing, edge to edge between dashed rules. */
  foot?: React.ReactNode;
}) {
  return (
    <div className={`${RAILS_WIDE} grid lg:grid-cols-[360px_1fr]`}>
      <div className="relative flex flex-col">
        <Dashes vertical className="absolute inset-y-0 right-0 max-lg:hidden" />
        {side}
      </div>
      <div className="flex min-w-0 flex-col">
        <div className="relative isolate flex flex-1 items-center justify-center overflow-hidden px-3 py-5 sm:px-8 sm:py-8">
          <Dashes className="absolute inset-x-0 top-0 lg:hidden" />
          {/* The section's light, pooled behind the drawing and gone well
            before the cell's edges. */}
          {glow && (
            <div
              aria-hidden
              className="absolute inset-0 -z-10 opacity-60 dark:opacity-70"
              style={{
                maskImage: "radial-gradient(ellipse 60% 62% at 50% 50%, black 30%, transparent 100%)",
              }}
            >
              <Glow seed={glow} liveIn={glow} />
            </div>
          )}
          {art}
        </div>
        {foot}
      </div>
    </div>
  );
}

export function BandHead({ title, lede }: { title: string[]; lede?: React.ReactNode }) {
  return (
    <Reveal className="px-6 pt-9 pb-7 sm:px-10">
      <h2 className="font-sans text-[1.875rem] leading-[1.05] font-medium tracking-[-0.035em] text-balance text-chalk sm:text-[2.125rem]">
        {/* The space keeps the lines apart for anything that reads the text,
            not the layout: crawlers, link previews, copy and paste. */}
        {title.map((line, i) => (
          <Fragment key={line}>
            {i > 0 && " "}
            <span className="block">{line}</span>
          </Fragment>
        ))}
      </h2>
      {lede && <p className="mt-3 max-w-[34ch] text-[15px] leading-[1.55] text-pretty text-ash">{lede}</p>}
    </Reveal>
  );
}

export function BandNote({
  title,
  text,
  keys,
  mono = false,
}: {
  title: string;
  text: React.ReactNode;
  keys?: string;
  /** The text is names or commands, set in mono. */
  mono?: boolean;
}) {
  return (
    <div className="relative px-6 py-5 sm:px-10">
      <Dashes className="absolute inset-x-0 top-0" />
      <div className="flex items-center justify-between gap-3">
        <h3 className="t-title text-[15px] text-chalk">{title}</h3>
        {keys && <Keys keys={keys} />}
      </div>
      <p className={`mt-1 ${mono ? "font-term text-[12.5px] leading-[1.7] text-ash" : "t-small"}`}>{text}</p>
    </div>
  );
}
