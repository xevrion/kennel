"use client";

import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import { Band, BandHead } from "@/components/ui/band";
import { Dashes } from "@/components/ui/frame";
import { Keys } from "@/components/ui/keys";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";
import { AccountsArt, LiveArt, MiniArt, PeekArt, RaceArt, RowsArt, Scaled, SplitArt, WorkspacesArt } from "./art";

// Many agents, side by side: the ways kennel keeps several agents in view
// at once, each drawn as the app draws it (./art). Built the way "The small
// things" is (components/details/tiles.tsx): the list on the left, the one
// picked drawn large on the right, taking turns while on screen. What the
// changelog calls in testing says so here.

type Item = { title: string; text: React.ReactNode; keys?: string; testing?: boolean; Art: () => React.ReactNode };

const ITEMS: Item[] = [
  {
    title: "Split view",
    text: "Up to four tabs on screen at once, in columns or stacked. Drag a tab onto the terminal to see the layout before you let go. Simple splits, one level deep.",
    keys: "ctrl+shift+\\",
    testing: true,
    Art: SplitArt,
  },
  {
    title: "Workspaces",
    text: "Named sets of folders, tabs and a split, like “Client work” and “Side project”. Every agent in them keeps running while you are in another.",
    keys: "alt+shift+space",
    testing: true,
    Art: WorkspacesArt,
  },
  {
    title: "Race the agents",
    text: "One task in two to four tabs at once, each the agent you pick, each in a new Git worktree off the same commit. Compare what each changed and keep one; it never lands over a file of yours.",
    keys: "alt+shift+r",
    testing: true,
    Art: RaceArt,
  },
  {
    title: "Peek",
    text: "Hold alt+shift and press v to see the tab you were on before, live, in a card over your pane. Let go and you are still where you were.",
    keys: "alt+shift+v",
    testing: true,
    Art: PeekArt,
  },
  {
    title: "The mini window",
    text: "A small window of the tabs waiting on you and what they ask, the ones working and the ones that finished, from every workspace. A click brings kennel up on that tab.",
    keys: "alt+shift+m",
    testing: true,
    Art: MiniArt,
  },
  {
    title: "Ports and changes on rows",
    text: "A dev server's :3000 on its row, a click away from your browser, and what an agent left uncommitted: +120 −30, 4 files. kennel itself never connects to the port.",
    testing: true,
    Art: RowsArt,
  },
  {
    title: "Another account at the limit",
    text: "At 80% of a window, kennel offers to continue the tab on another account with room. Nothing switches by itself.",
    testing: true,
    Art: AccountsArt,
  },
];

// How long each one shows when they take turns: long enough for its
// drawing to play its moment through.
const TURN = 6500;

export function SideBand() {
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
    <div
      ref={ref}
      data-live={on ? "on" : "off"}
      onPointerEnter={(e) => e.pointerType === "mouse" && setHeld(true)}
      onPointerLeave={() => setHeld(false)}
    >
      <Band
        glow="side-by-side"
        side={
          <>
            <BandHead title={["Many agents,", "side by side."]} lede="Keep several in view at once, and try one task on more than one. All of it in testing." />
            <ul className="pb-4">
              {ITEMS.map((it, i) => {
                const lit = i === active;
                return (
                  <li key={it.title} className="relative">
                    <Dashes className="absolute inset-x-0 top-0" />
                    <button
                      type="button"
                      aria-pressed={lit}
                      onClick={() => {
                        setActive(i);
                        setPicked(true);
                      }}
                      onPointerEnter={(e) => e.pointerType === "mouse" && setActive(i)}
                      className={`t-title relative flex min-h-11 w-full cursor-pointer items-center px-6 py-2.5 text-left text-[15px] transition-colors duration-200 sm:px-10 ${
                        lit ? "text-chalk" : "text-smoke hover:text-ash"
                      }`}
                    >
                      {it.title}
                      {/* The turn's progress, along the row's foot. */}
                      {playing && lit && (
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
          <div className="grid w-full max-w-[560px] min-w-0 grid-cols-[minmax(0,1fr)]">
            <AnimatePresence initial={false} mode="popLayout">
              <motion.div
                key={active}
                className="min-w-0 [grid-area:1/1]"
                initial={reduce ? { opacity: 0 } : { opacity: 0, y: 8 }}
                animate={{ opacity: 1, y: 0 }}
                exit={reduce ? { opacity: 0 } : { opacity: 0, y: -6 }}
                transition={{ type: "spring", bounce: 0, duration: 0.35 }}
              >
                <div aria-hidden className="flex min-w-0 justify-center">
                  <Scaled>
                    <LiveArt.Provider value={on && !reduce}>
                      <item.Art />
                    </LiveArt.Provider>
                  </Scaled>
                </div>
                <div className="mt-5 flex min-h-[5lh] flex-col gap-2">
                  <p className="t-small max-w-[48ch] text-chalk/85">
                    {item.text}
                    {item.testing && <span className="text-smoke"> In testing: built and covered by automated tests, not yet used by a person on a real screen.</span>}
                  </p>
                  {item.keys && (
                    <p className="t-small flex items-center gap-2 text-smoke">
                      <Keys keys={item.keys} />
                    </p>
                  )}
                </div>
              </motion.div>
            </AnimatePresence>
          </div>
        }
      />
    </div>
  );
}
