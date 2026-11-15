"use client";

import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import { Band, BandHead } from "@/components/ui/band";
import { Dashes } from "@/components/ui/frame";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";
import { AccountsArt } from "./art/accounts";
import { BranchesArt } from "./art/branches";
import { ClosedArt } from "./art/closed";
import { CodeArt } from "./art/code";
import { LimitsArt } from "./art/limits";
import { OvernightArt } from "./art/overnight";
import { QueueArt } from "./art/queue";
import { Themes } from "./themes";

// 07 Small things: eight things kennel does for you, each a drawing of its
// own (./art, ./themes), shown one at a time beside the list of them.

type Item = { title: string; text: React.ReactNode; keys?: string; Art: () => React.ReactNode };

const ITEMS: Item[] = [
  { title: "Plan limits in view", text: "Your Claude and Codex limits, and when they reset.", keys: "alt+l", Art: LimitsArt },
  {
    title: "Keeps going overnight",
    text: "Hit a limit at 2am? kennel types “continue” the minute it resets.",
    Art: OvernightArt,
  },
  {
    title: "Queue the next message",
    text: "Type it while the agent works; it goes in when the turn ends.",
    keys: "alt+a",
    Art: QueueArt,
  },
  { title: "Branches and worktrees", text: "Every row shows its branch. Start a tab in a fresh worktree.", Art: BranchesArt },
  {
    title: "Two accounts, side by side",
    text: "Folders carry their own environment: work in one, personal in another.",
    Art: AccountsArt,
  },
  {
    title: "Close the window, not the work",
    text: "Your agents keep working with the window closed, and kennel still tells you when one needs you.",
    Art: ClosedArt,
  },
  {
    title: "A terminal that knows code",
    text: (
      <>
        Click <span className="t-code text-chalk/90">src/main.rs:42</span> to open your editor there. A file link opens the same way and is never run; a link to a folder opens nothing. Hover an image to see it.
      </>
    ),
    Art: CodeArt,
  },
  { title: "33 themes", text: "Every one checked for contrast, light and dark.", Art: Themes },
];

// How long each one shows when they take turns: long enough for its
// drawing to play its moment through.
const TURN = 6500;

// The heading and the eight as a list on the left; the one picked, drawn
// large, on the right. They take turns while the band is on screen, a bar
// filling under the one showing; hovering a name shows it, and once you
// click one they stop taking turns.
export function Tiles() {
  const [ref, on] = useVisible<HTMLDivElement>();
  const reduce = usePrefersReducedMotion();
  const [active, setActive] = useState(0);
  const [held, setHeld] = useState(false);
  const [picked, setPicked] = useState(false);
  const playing = on && !reduce && !held && !picked;

  useEffect(() => {
    if (!playing) return;
    const t = setTimeout(() => setActive((a) => (a + 1) % ITEMS.length), TURN);
    return () => clearTimeout(t);
  }, [playing, active]);

  const item = ITEMS[active];
  return (
    <div ref={ref} onPointerEnter={(e) => e.pointerType === "mouse" && setHeld(true)} onPointerLeave={() => setHeld(false)}>
      <Band
        glow="details"
        side={
          <>
            <BandHead title={["The small things,", "done for you."]} lede="The chores between your prompts, handled." />
            <ul className="pb-4">
              {ITEMS.map((it, i) => {
                const on = i === active;
                return (
                  <li key={it.title} className="relative">
                    <Dashes className="absolute inset-x-0 top-0" />
                    <button
                      type="button"
                      aria-pressed={on}
                      onClick={() => {
                        setActive(i);
                        setPicked(true);
                      }}
                      onPointerEnter={(e) => e.pointerType === "mouse" && setActive(i)}
                      className={`t-title relative flex w-full cursor-pointer items-center px-6 py-2.5 text-left text-[15px] transition-colors duration-200 sm:px-10 ${
                        on ? "text-chalk" : "text-smoke hover:text-ash"
                      }`}
                    >
                      {it.title}
                      {/* The turn's progress, along the row's foot. */}
                      {playing && on && (
                        <span aria-hidden className="absolute inset-x-6 bottom-0 h-px overflow-hidden sm:inset-x-10">
                          <motion.span
                            key={active}
                            className="block size-full origin-left bg-chalk"
                            initial={{ scaleX: 0 }}
                            animate={{ scaleX: 1 }}
                            transition={{ duration: TURN / 1000, ease: "linear" }}
                          />
                        </span>
                      )}
                    </button>
                  </li>
                );
              })}
            </ul>
          </>
        }
        art={
          <div className="grid w-full max-w-[540px]">
            <AnimatePresence initial={false} mode="popLayout">
              <motion.div
                key={active}
                className="[grid-area:1/1]"
                initial={reduce ? { opacity: 0 } : { opacity: 0, y: 8, filter: "blur(3px)" }}
                animate={{ opacity: 1, y: 0, filter: "blur(0px)" }}
                exit={reduce ? { opacity: 0 } : { opacity: 0, y: -6, filter: "blur(3px)" }}
                transition={{ type: "spring", bounce: 0, duration: 0.35 }}
              >
                {/* Drawn at the app's size, shown half again as large. */}
                <div className="flex h-[220px] justify-center sm:h-[330px]" aria-hidden>
                  <item.Art />
                </div>
                <p className="t-small mt-5 min-h-[3lh] max-w-[46ch] text-chalk/85">
                  {item.text}
                  {item.keys && <span className="sr-only"> Key: {item.keys}.</span>}
                </p>
              </motion.div>
            </AnimatePresence>
          </div>
        }
      />
    </div>
  );
}
