"use client";

import { useEffect, useRef, useState } from "react";
import { motion, useMotionValue, useReducedMotion, useSpring, useTransform } from "motion/react";

// kennel's icon, built as three real panes in space: two sessions asleep
// behind, and the one in front waiting on you. They lean toward the pointer
// and fan apart when it comes near.

const W = 300;
const H = 224;
// Each pane sits this far down and left of the one behind, as in the icon.
const STEP_X = -40;
const STEP_Y = 52;

const PANES = [
  { from: "#64646e", to: "#4c4c55", line: "#393940", bar: "#45454d", z: -1 },
  { from: "#a9a9b3", to: "#8a8a95", line: "#5f5f69", bar: "#71717b", z: 0 },
];

export function HeroPanes() {
  const box = useRef<HTMLDivElement>(null);
  const reduce = useReducedMotion();
  const px = useMotionValue(0);
  const py = useMotionValue(0);
  const [near, setNear] = useState(false);
  const spring = { stiffness: 120, damping: 18, mass: 0.6 };
  const rotateY = useSpring(useTransform(px, (v) => v * 16), spring);
  const rotateX = useSpring(useTransform(py, (v) => -v * 12), spring);
  const fan = useSpring(0, { stiffness: 140, damping: 20 });

  useEffect(() => {
    if (reduce) return;
    const move = (e: PointerEvent) => {
      const r = box.current?.getBoundingClientRect();
      if (!r) return;
      const cx = r.left + r.width / 2;
      const cy = r.top + r.height / 2;
      // How far the pointer is from the panes, in their own sizes, clamped.
      px.set(Math.max(-1, Math.min(1, (e.clientX - cx) / (r.width * 1.4))));
      py.set(Math.max(-1, Math.min(1, (e.clientY - cy) / (r.height * 1.4))));
      const d = Math.hypot((e.clientX - cx) / r.width, (e.clientY - cy) / r.height);
      setNear(d < 0.9);
    };
    window.addEventListener("pointermove", move, { passive: true });
    return () => window.removeEventListener("pointermove", move);
  }, [px, py, reduce]);

  useEffect(() => {
    fan.set(near ? 1 : 0);
  }, [near, fan]);

  const depth = useTransform(fan, (f) => 60 + f * 70);
  const spread = useTransform(fan, (f) => 1 + f * 0.35);

  return (
    <div ref={box} className="pointer-events-none select-none [perspective:1100px]" aria-hidden>
      <motion.div
        className="relative [transform-style:preserve-3d]"
        style={{ width: W - STEP_X * 2, height: H + STEP_Y * 2, rotateX, rotateY }}
      >
        {PANES.map((p, i) => (
          <Pane key={i} index={i} depth={depth} spread={spread}>
            <div
              className="absolute inset-0 rounded-[30px]"
              style={{ background: `linear-gradient(180deg, ${p.from}, ${p.to})` }}
            />
            <span
              className="absolute top-[17px] left-[26px] size-[22px] rounded-full"
              style={{ boxShadow: `inset 0 0 0 5px ${p.line}` }}
            />
            <span
              className="absolute top-[22px] left-[62px] h-[12px] w-[84px] rounded-full"
              style={{ background: p.bar }}
            />
          </Pane>
        ))}
        <Pane index={2} depth={depth} spread={spread}>
          <div className="absolute inset-0 rounded-[30px] bg-[linear-gradient(180deg,#ffffff,#e3e3e9)] shadow-[0_30px_60px_-24px_rgb(0_0_0/0.6)]" />
          {/* the tab waiting on you */}
          <span className="absolute top-[27px] left-[27px] size-[34px]">
            <span className="halo absolute inset-0 rounded-full bg-[#ffb52e]" />
            <span className="absolute inset-0 rounded-full bg-[linear-gradient(180deg,#ffc94a,#ff9a0a)]" />
          </span>
          <span className="absolute top-[35px] left-[76px] h-[18px] w-[112px] rounded-full bg-[#c4c4cc]" />
          <svg className="absolute top-[96px] left-[36px]" width="60" height="78" viewBox="0 0 60 78" fill="none">
            <path d="M8 8 L48 39 L8 70" stroke="#17171b" strokeWidth="16" strokeLinecap="round" strokeLinejoin="round" />
          </svg>
          <span className="caret absolute top-[150px] left-[112px] h-[28px] w-[80px] rounded-full bg-[#17171b]" />
        </Pane>
      </motion.div>
    </div>
  );
}

function Pane({
  index,
  depth,
  spread,
  children,
}: {
  index: number;
  depth: ReturnType<typeof useTransform<number, number>>;
  spread: ReturnType<typeof useTransform<number, number>>;
  children: React.ReactNode;
}) {
  // 0 is the back pane, 2 the front.
  const back = 2 - index;
  const x = useTransform(spread, (s) => back * -STEP_X * s);
  const y = useTransform(spread, (s) => STEP_Y * 2 - back * STEP_Y * s);
  const z = useTransform(depth, (d) => -back * d);
  return (
    <motion.div className="absolute top-0 left-0" style={{ width: W, height: H, x, y, z }}>
      {children}
    </motion.div>
  );
}
