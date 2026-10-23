"use client";

import { AnimatePresence, motion, MotionConfig } from "motion/react";
import { useEffect, useRef, useState } from "react";
import { Keys } from "@/components/ui/keys";
import { StatusMark } from "@/components/ui/marks";

// The three scenes of "Undo, ask, brake": each plays its feature once in a
// few beats when the band (band.tsx) gives it the turn, then calls `onDone`.
// Resting, or with reduced motion, each stands still on the beat that says
// the most.

const SPRING = { type: "spring", bounce: 0.25, duration: 0.5 } as const;

// Steps through the beats, ms[i] each, from the first, while `play`; after
// the last it calls `onDone`. Not playing, it rests on `still`.
function useBeats(ms: readonly number[], play: boolean, still: number, onDone: () => void) {
  const [beat, setBeat] = useState(0);
  const [wasPlaying, setWasPlaying] = useState(play);
  if (play !== wasPlaying) {
    setWasPlaying(play);
    if (play) setBeat(0);
  }
  const done = useRef(onDone);
  useEffect(() => {
    done.current = onDone;
  });
  useEffect(() => {
    if (!play) return;
    const t = setTimeout(() => (beat + 1 < ms.length ? setBeat(beat + 1) : done.current()), ms[beat]);
    return () => clearTimeout(t);
  }, [beat, play, ms]);
  return play ? beat : still;
}

export type SceneProps = { play: boolean; onDone: () => void };

// `text`, typed out a character every `every` ms while `on`.
function useTyped(text: string, on: boolean, every = 38) {
  const [n, setN] = useState(0);
  useEffect(() => {
    if (!on) return;
    const t = setInterval(() => setN((n) => Math.min(n + 1, text.length)), every);
    return () => {
      clearInterval(t);
      setN(0);
    };
  }, [on, text, every]);
  return on ? text.slice(0, n) : text;
}

function Stage({ children }: { children: React.ReactNode }) {
  return (
    <div aria-hidden className="relative flex h-[252px] flex-col pt-8 font-term text-[12px] leading-[1.7]">
      <MotionConfig transition={SPRING} reducedMotion="user">
        {children}
      </MotionConfig>
    </div>
  );
}

const SURFACE = "rounded-[10px] bg-foreground/[0.045]";

// ---------- undo: an rm -rf, then the timeline brings src/ back ----------

const UNDO_BEATS = [1300, 1500, 1900, 2400] as const;
const FILES = [
  { name: "auth.rs", gone: true },
  { name: "upload.rs", gone: true },
  { name: "retry.rs", gone: true },
  { name: "main.rs", gone: false },
];

export function UndoScene({ play, onDone }: SceneProps) {
  const beat = useBeats(UNDO_BEATS, play, 3, onDone);
  const deleted = beat === 1 || beat === 2;
  return (
    <Stage>
      <div className="mb-2.5 flex items-center gap-2 text-ash">
        <span className="text-smoke">claude</span>
        <span>Bash(rm -rf src/)</span>
      </div>
      <div className={`${SURFACE} px-3.5 py-2.5`}>
        <div className="flex justify-between text-smoke">
          <span>src/</span>
          <AnimatePresence initial={false}>
            {deleted && (
              <motion.span key="d" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} className="text-flare">
                3 deleted
              </motion.span>
            )}
          </AnimatePresence>
        </div>
        {FILES.map((f, i) => {
          const gone = f.gone && deleted;
          return (
            <motion.div
              key={f.name}
              animate={{ opacity: gone ? 0.45 : 1, x: gone ? 4 : 0 }}
              transition={{ ...SPRING, delay: gone ? i * 0.08 : i * 0.06 }}
              className={`relative w-fit ${gone ? "text-flare" : beat === 3 && f.gone ? "text-chalk" : "text-ash"}`}
            >
              {f.name}
              <motion.span
                className="absolute inset-x-0 top-1/2 h-px origin-left bg-flare"
                animate={{ scaleX: gone ? 1 : 0 }}
                transition={{ duration: 0.3, delay: gone ? i * 0.08 : 0 }}
              />
            </motion.div>
          );
        })}
      </div>
      <div className="relative mt-2.5 h-11">
        <AnimatePresence initial={false}>
          {beat === 2 && (
            <motion.div
              key="row"
              initial={{ opacity: 0, y: 8, scale: 0.97 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={{ opacity: 0, scale: 0.97 }}
              className={`${SURFACE} absolute inset-0 flex items-center justify-between gap-3 pr-1.5 pl-3.5`}
            >
              <span className="truncate text-ash">01:44 before claude started</span>
              <motion.span
                className="flex-none rounded-full bg-primary px-3 py-0.5 font-sans text-[12px] font-medium text-primary-foreground"
                animate={{ scale: [1, 1, 0.92, 1] }}
                transition={{ type: "tween", duration: 0.5, times: [0, 0.6, 0.8, 1], delay: 1.2 }}
              >
                Restore
              </motion.span>
            </motion.div>
          )}
          {beat === 3 && (
            <motion.div
              key="toast"
              initial={{ opacity: 0, y: 8, scale: 0.97 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={{ opacity: 0, y: -4 }}
              className="absolute inset-0 flex items-center justify-center gap-2 font-sans text-[13px] text-chalk"
            >
              <Check />3 files came back
            </motion.div>
          )}
        </AnimatePresence>
      </div>
    </Stage>
  );
}

function Check() {
  return (
    <svg viewBox="0 0 16 16" className="size-3.5" fill="none" stroke="currentColor" strokeWidth={1.75} strokeLinecap="round" strokeLinejoin="round">
      <path d="m3.5 8.5 3 3 6-7" />
    </svg>
  );
}

// ---------- ask: point at a line, see who wrote it, ask it why ----------

const ASK_BEATS = [1100, 1300, 2700, 1500] as const;
const CODE = [
  [40, "let mut delay = 250;"],
  [41, "for attempt in 0..5 {"],
  [42, "    retry(&req, delay)?;"],
  [43, "    delay *= 2;"],
  [44, "}"],
] as const;
const QUESTION = "Why did you write src/upload.rs:42?";

export function AskScene({ play, onDone }: SceneProps) {
  const beat = useBeats(ASK_BEATS, play, 3, onDone);
  const typed = useTyped(QUESTION, play && beat >= 2);
  return (
    <Stage>
      <div className={`${SURFACE} py-2`}>
        {CODE.map(([n, line]) => {
          const picked = n === 42 && beat >= 1;
          return (
            <div key={n} className="relative flex gap-3 px-3.5 whitespace-pre">
              {picked && (
                <motion.span
                  className="absolute inset-0 bg-foreground/[0.07]"
                  initial={{ opacity: 0 }}
                  animate={{ opacity: 1 }}
                />
              )}
              <span className="relative w-5 text-right text-smoke">{n}</span>
              <span className={`relative ${picked ? "text-chalk" : "text-ash"}`}>{line}</span>
            </div>
          );
        })}
      </div>
      <div className="relative mt-2.5 h-[66px]">
        <AnimatePresence initial={false}>
          {beat >= 1 && (
            <motion.div
              key="who"
              initial={{ opacity: 0, y: -6, scale: 0.97 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={{ opacity: 0 }}
              className="absolute inset-x-0 top-0 px-3.5"
            >
              <div className="text-ash">
                <span className="text-chalk">claude</span> · 2 days ago · exact
              </div>
              <div className="truncate text-smoke">&ldquo;retry the upload with backoff&rdquo;</div>
              {beat >= 2 && (
                <div className="truncate text-chalk">
                  <span className="text-smoke">&gt; </span>
                  {typed}
                  <span className="caret ml-px inline-block h-[1.1em] w-[7px] translate-y-[2px] bg-chalk/80" />
                </div>
              )}
            </motion.div>
          )}
        </AnimatePresence>
      </div>
    </Stage>
  );
}

// ---------- brake: a tab's share climbs to its brake, and stops ----------

const BRAKE_BEATS = [2600, 900, 2600] as const;
// The bar is full at 25% of the window, so the 20% brake sits at 80%.
const FULL = 25;
const pct = (share: number) => `${(share / FULL) * 100}%`;

export function BrakeScene({ play, onDone }: SceneProps) {
  const beat = useBeats(BRAKE_BEATS, play, 2, onDone);
  const climbing = beat === 0;
  const braked = beat > 0;
  return (
    <Stage>
      <div className="mb-2.5 flex justify-between text-smoke">
        <span>5-hour window</span>
        <span className="text-ash">42%</span>
      </div>
      <div className={`${SURFACE} space-y-1.5 px-3.5 py-3`}>
        {/* kennel presses esc at the brake, and puts the tab to sleep if the
            agent goes on working. */}
        <Row name="api-fix" status={beat === 2 ? "asleep" : "working"} note={braked ? "Braked" : null}>
          <motion.span
            className={`absolute inset-y-0 left-0 rounded-full transition-colors duration-500 ${braked ? "bg-ash/50" : "bg-chalk"}`}
            initial={false}
            animate={{ width: climbing ? [pct(6), pct(20)] : pct(20) }}
            transition={climbing ? { type: "tween", duration: 2.4, ease: [0.4, 0, 0.6, 1] } : { duration: 0 }}
          />
          <span className="absolute -inset-y-1.5 w-px bg-flare" style={{ left: pct(20) }} />
        </Row>
        <Row name="site" status="working">
          <span className="absolute inset-y-0 left-0 rounded-full bg-ash/50" style={{ width: pct(9) }} />
        </Row>
        <Row name="docs" status="asleep">
          <span className="absolute inset-y-0 left-0 rounded-full bg-ash/50" style={{ width: pct(4) }} />
        </Row>
      </div>
      <div className="mt-2.5 grid h-7 place-items-center *:col-start-1 *:row-start-1">
        <AnimatePresence initial={false}>
          {beat === 1 && (
            <motion.div
              key="esc"
              initial={{ opacity: 0, scale: 0.8 }}
              animate={{ opacity: 1, scale: 1 }}
              transition={{ type: "spring", bounce: 0.55, duration: 0.45 }}
              exit={{ opacity: 0, scale: 0.9 }}
              className="flex items-center gap-2 font-sans text-[13px] text-ash"
            >
              kennel pressed <Keys keys="esc" />
            </motion.div>
          )}
          {beat === 2 && (
            <motion.div
              key="kept"
              initial={{ opacity: 0, y: 6 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0 }}
              className="font-sans text-[13px] text-ash"
            >
              Stopped at 20%. The session is kept.
            </motion.div>
          )}
        </AnimatePresence>
      </div>
    </Stage>
  );
}

function Row({
  name,
  status,
  note = null,
  children,
}: {
  name: string;
  status: "working" | "asleep";
  note?: string | null;
  children: React.ReactNode;
}) {
  return (
    <div className="flex items-center gap-3">
      <span className="flex w-[74px] flex-none items-center gap-2">
        <StatusMark status={status} label={false} tone="page" />
        <span className={status === "working" ? "text-chalk" : "text-ash"}>{name}</span>
      </span>
      <span className="relative h-1 flex-1 rounded-full bg-foreground/[0.06]">{children}</span>
      {/* The note and its blank share one cell, so a swap never adds a line. */}
      <span className="grid w-12 flex-none justify-items-end">
        <AnimatePresence initial={false}>
          {note && (
            <motion.span
              key={note}
              initial={{ opacity: 0, filter: "blur(3px)" }}
              animate={{ opacity: 1, filter: "blur(0px)" }}
              exit={{ opacity: 0, filter: "blur(3px)" }}
              className="col-start-1 row-start-1 text-flare"
            >
              {note}
            </motion.span>
          )}
        </AnimatePresence>
      </span>
    </div>
  );
}

const sum = (ms: readonly number[]) => ms.reduce((a, b) => a + b, 0);
// How long each scene plays, for the heading's progress bar.
export const SCENE_MS = [sum(UNDO_BEATS), sum(ASK_BEATS), sum(BRAKE_BEATS)] as const;
