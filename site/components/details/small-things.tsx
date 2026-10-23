"use client";

import { useEffect, useLayoutEffect, useState } from "react";
import { BandHead } from "@/components/ui/band";
import { Dashes } from "@/components/ui/frame";
import { Keys } from "@/components/ui/keys";
import { RAILS_WIDE } from "@/lib/rails";
import { usePrefersReducedMotion, useSeen, useVisible } from "@/lib/use-visible";
import { Accounts, Branches, Closed, Code, Limits, Overnight, Queue, Themes } from "./drawings";

// 07 Small things: the heading on the left, and eight cells beside it, each
// a small line drawing of one thing kennel does for you. A drawing plays
// its one live bit once as it comes into view, and again whenever the
// pointer comes onto its cell; at rest it shows the thing done.

type Item = {
  title: string;
  text: React.ReactNode;
  keys?: string;
  Art: (p: { run: number; live?: boolean }) => React.ReactNode;
};

const ITEMS: Item[] = [
  { title: "Plan limits in view", text: "Your Claude and Codex limits, and when they reset.", keys: "alt+l", Art: Limits },
  { title: "Keeps going overnight", text: "Hit a limit at 2am? kennel types “continue” the minute it resets.", Art: Overnight },
  {
    title: "Queue the next message",
    text: "Type it while the agent works; it goes in when the turn ends.",
    keys: "alt+a",
    Art: Queue,
  },
  { title: "Branches and worktrees", text: "Every row shows its branch. Start a tab in a fresh worktree.", Art: Branches },
  {
    title: "Two accounts, side by side",
    text: "Folders carry their own environment: work in one, personal in another.",
    Art: Accounts,
  },
  {
    title: "Close the window, not the work",
    text: "Your agents keep working with the window closed, and kennel still tells you when one needs you.",
    Art: Closed,
  },
  {
    title: "A terminal that knows code",
    text: (
      <>
        Click <span className="t-code text-chalk/90">src/main.rs:42</span> to open your editor there. Hover an image to see it.
      </>
    ),
    Art: Code,
  },
  { title: "33 themes", text: "Every one checked for contrast, light and dark.", Art: Themes },
];

function Cell({ item, index }: { item: Item; index: number }) {
  const [ref, seen] = useSeen<HTMLDivElement>("0px 0px -15% 0px");
  const [live, liveOn] = useVisible<HTMLDivElement>();
  const reduce = usePrefersReducedMotion();
  const [run, setRun] = useState(0);

  // Once on first view, a beat after the cell before it.
  useEffect(() => {
    if (!seen || reduce) return;
    const t = setTimeout(() => setRun((r) => r || 1), 150 + (index % 4) * 140);
    return () => clearTimeout(t);
  }, [seen, reduce, index]);

  // Every drawing is drawn at the same scale; its box is fitted to what it
  // draws at rest, so none is cropped and none sits in empty space. What a
  // play moves past that box still shows.
  useLayoutEffect(() => {
    const svg = live.current?.querySelector("svg");
    if (!svg) return;
    const b = svg.getBBox();
    const pad = 4;
    svg.setAttribute("viewBox", `${b.x - pad} ${b.y - pad} ${b.width + pad * 2} ${b.height + pad * 2}`);
    svg.setAttribute("width", `${Math.ceil(b.width + pad * 2)}`);
    svg.setAttribute("height", `${Math.ceil(b.height + pad * 2)}`);
  }, [live]);

  const { Art } = item;
  return (
    <div
      ref={ref}
      className="relative grid content-center items-center gap-x-5 gap-y-3 px-4 py-5 sm:px-6 sm:py-6 xl:grid-cols-[180px_1fr]"
      onPointerEnter={(e) => e.pointerType === "mouse" && seen && !reduce && setRun((r) => r + 1)}
    >
      {/* Every cell rules its top and left; the grid sits a pixel up and
          left of its clip, so the outer ones fall on the band's own lines. */}
      <Dashes className="absolute inset-x-0 top-0" />
      <Dashes vertical className="absolute inset-y-0 left-0" />
      {item.keys && (
        <span className="absolute top-4 right-4 max-sm:hidden">
          <Keys keys={item.keys} />
        </span>
      )}
      <div
        ref={live}
        aria-hidden
        className="flex h-[110px] items-center sm:h-[150px] justify-center [&>svg]:h-auto [&>svg]:max-w-full [&>svg]:overflow-visible"
      >
        <Art run={run} live={liveOn} />
      </div>
      <div>
        <h3 className="t-title text-[15px] text-balance text-chalk">{item.title}</h3>
        <p className="t-small mt-1 max-w-[36ch]">
          {item.text}
          {item.keys && <span className="sr-only"> Key: {item.keys}.</span>}
        </p>
      </div>
    </div>
  );
}

export function SmallThings() {
  return (
    <div className={`${RAILS_WIDE} overflow-hidden`}>
      <div className="-mt-px -ml-px grid grid-cols-2 lg:grid-cols-3">
        <div className="relative col-span-2 lg:col-span-1">
          <Dashes className="absolute inset-x-0 top-0" />
          <Dashes vertical className="absolute inset-y-0 left-0" />
          <BandHead title={["The small things,", "done for you."]} lede="The chores between your prompts, handled." />
        </div>
        {ITEMS.map((item, i) => (
          <Cell key={item.title} item={item} index={i} />
        ))}
      </div>
    </div>
  );
}
