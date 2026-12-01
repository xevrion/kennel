"use client";

import { motion } from "motion/react";
import { useState } from "react";
import { AskScene, BrakeScene, SCENE_MS, UndoScene } from "@/components/did/scenes";
import { Dashes, Wrap } from "@/components/ui/frame";
import { RAILS_WIDE } from "@/lib/rails";
import { Keys } from "@/components/ui/keys";
import { Reveal } from "@/components/ui/rise";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";

// "Undo, ask, brake.": the heading's three words are the band's controls.
// The scenes take turns, one at a time, while the band is on screen: the
// word for the one playing is lit with a bar filling under it, and the other
// two cells dim. A word or a cell, clicked, takes the turn. With reduced
// motion nothing plays and nothing dims; every scene rests on its last beat.

const THREE = [
  {
    word: "Undo,",
    keys: "alt+shift+u",
    title: "Undo what an agent did",
    Scene: UndoScene,
    text: "An rm -rf or a git reset --hard? Preview what changed and bring the files back. Off until you turn it on in Settings › Undo.",
  },
  {
    word: "ask,",
    keys: "alt+shift+y",
    title: "Ask who wrote a line",
    Scene: AskScene,
    text: "Point at a line and open the session that wrote it, with the question typed in. It shows the lines a session took out too, and which session.",
  },
  {
    word: "brake.",
    keys: null,
    title: "Brake the tab eating your limit",
    Scene: BrakeScene,
    text: "See each tab's share of your usage, and stop it when it hits the cap you set. Experimental: tested with stand-in agents, not yet on a real Claude run.",
  },
] as const;

export function DidBand() {
  const [ref, on] = useVisible<HTMLDivElement>();
  const reduce = usePrefersReducedMotion();
  const [active, setActive] = useState(0);
  const playing = on && !reduce;
  const next = () => setActive((a) => (a + 1) % THREE.length);

  return (
    <div ref={ref} className="pt-9 sm:pt-11">
      <Wrap>
        <Reveal>
          <h2 className="t-h2 text-center text-chalk">
            {THREE.map((f, i) => {
              const lit = reduce || i === active;
              return (
                <span key={f.word}>
                  {i > 0 && " "}
                  <button
                    type="button"
                    onClick={() => setActive(i)}
                    aria-pressed={!reduce && i === active}
                    aria-label={`show ${f.title.toLowerCase()}`}
                    className={`relative cursor-pointer tracking-[inherit] transition-colors pointer-coarse:before:absolute pointer-coarse:before:-inset-y-2 pointer-coarse:before:inset-x-0 pointer-coarse:before:content-[''] duration-500 ease-(--ease-ui) ${
                      lit ? "text-chalk" : "text-smoke hover:text-ash"
                    }`}
                  >
                    {f.word}
                    {/* The turn's progress, under the word without its comma. */}
                    {playing && i === active && (
                      <span aria-hidden className="absolute inset-x-[0.04em] -bottom-[0.1em] h-[3px] overflow-hidden rounded-full bg-foreground/10">
                        <motion.span
                          key={active}
                          className="block size-full origin-left rounded-full bg-chalk"
                          initial={{ scaleX: 0 }}
                          animate={{ scaleX: 1 }}
                          transition={{ duration: SCENE_MS[i] / 1000, ease: "linear" }}
                        />
                      </span>
                    )}
                  </button>
                </span>
              );
            })}
          </h2>
        </Reveal>
      </Wrap>

      <div className={`relative mt-9 sm:mt-11 ${RAILS_WIDE}`}>
        <Dashes />
        <ul className="grid grid-cols-1 lg:grid-cols-3">
          {THREE.map((f, i) => {
            const lit = reduce || i === active;
            return (
              <li
                key={f.title}
                onClick={() => setActive(i)}
                className={`relative flex flex-col px-6 pt-2 pb-7 sm:px-10 ${lit ? "" : "cursor-pointer"}`}
              >
                {i > 0 && <Dashes className="absolute inset-x-0 top-0 lg:hidden" />}
                {i > 0 && <Dashes vertical className="absolute inset-y-0 left-0 max-lg:hidden" />}
                <div className={`transition-[opacity,filter] duration-700 ease-(--ease-ui) ${lit ? "" : "opacity-90 grayscale"}`}>
                  <f.Scene play={playing && i === active} onDone={next} />
                </div>
                <div className="mt-4 flex items-center justify-between gap-3">
                  <h3 className={`t-title text-[17px] transition-colors duration-500 ${lit ? "text-chalk" : "text-ash"}`}>{f.title}</h3>
                  {f.keys ? <Keys keys={f.keys} /> : <span className="t-small flex-none whitespace-nowrap text-smoke">tab menu</span>}
                </div>
                <p className="t-small mt-2">{f.text}</p>
              </li>
            );
          })}
        </ul>
      </div>
    </div>
  );
}
