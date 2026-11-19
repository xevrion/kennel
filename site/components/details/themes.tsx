"use client";

import { animate, motion, useMotionValue, useTransform, type MotionValue } from "motion/react";
import { useEffect, useRef, useState } from "react";
import { FACES, LINE, onFront, poly } from "@/components/ui/iso";
import { usePrefersReducedMotion, useVisible } from "@/lib/use-visible";

// kennel's 33 themes as 33 cards stood on edge, front to back, each painted
// as a tiny window in that theme's own colours (desktop/src/ui/palettes.rs:
// bg, sidebar, text, accent). A swell runs through them, lifting a few at a
// time so you see more of each; under the pointer it follows the pointer.
// It runs only while on screen; with reduced motion the cards rest at their
// base heights.

const THEMES = [
  { dark: true, bg: "#141415", side: "#0e0e0f", fg: "#edece7", accent: "#ffa21a" }, // kennel
  { dark: true, bg: "#000000", side: "#000000", fg: "#edece7", accent: "#ffa21a" }, // kennel-black
  { dark: true, bg: "#1e1e2e", side: "#181825", fg: "#cdd6f4", accent: "#cba6f7" }, // kennel-dark
  { dark: true, bg: "#1e1e2e", side: "#181825", fg: "#cdd6f4", accent: "#cba6f7" }, // catppuccin-mocha
  { dark: true, bg: "#24273a", side: "#1e2030", fg: "#cad3f5", accent: "#c6a0f6" }, // catppuccin-macchiato
  { dark: true, bg: "#303446", side: "#292c3c", fg: "#c6d0f5", accent: "#ca9ee6" }, // catppuccin-frappe
  { dark: true, bg: "#1a1b26", side: "#16161e", fg: "#c0caf5", accent: "#7aa2f7" }, // tokyo-night
  { dark: true, bg: "#24283b", side: "#1f2335", fg: "#c0caf5", accent: "#7aa2f7" }, // tokyo-night-storm
  { dark: true, bg: "#191724", side: "#1f1d2e", fg: "#e0def4", accent: "#c4a7e7" }, // rose-pine
  { dark: true, bg: "#232136", side: "#2a273f", fg: "#e0def4", accent: "#c4a7e7" }, // rose-pine-moon
  { dark: true, bg: "#282828", side: "#1d2021", fg: "#ebdbb2", accent: "#fe8019" }, // gruvbox-dark
  { dark: true, bg: "#2d353b", side: "#232a2e", fg: "#d3c6aa", accent: "#a7c080" }, // everforest-dark
  { dark: true, bg: "#1f1f28", side: "#16161d", fg: "#dcd7ba", accent: "#7e9cd8" }, // kanagawa-wave
  { dark: true, bg: "#2e3440", side: "#3b4252", fg: "#d8dee9", accent: "#88c0d0" }, // nord
  { dark: true, bg: "#282a36", side: "#21222c", fg: "#f8f8f2", accent: "#bd93f9" }, // dracula
  { dark: true, bg: "#282c33", side: "#2f343e", fg: "#dce0e5", accent: "#74ade8" }, // one-dark
  { dark: true, bg: "#0d1117", side: "#010409", fg: "#f0f6fc", accent: "#4493f8" }, // github-dark
  { dark: true, bg: "#212830", side: "#151b23", fg: "#d1d7e0", accent: "#478be6" }, // github-dark-dimmed
  { dark: true, bg: "#0d1016", side: "#1f2127", fg: "#bfbdb6", accent: "#5ac1fe" }, // ayu-dark
  { dark: true, bg: "#242835", side: "#353944", fg: "#cccac2", accent: "#72cffe" }, // ayu-mirage
  { dark: true, bg: "#002b36", side: "#073642", fg: "#93a1a1", accent: "#268bd2" }, // solarized-dark
  { dark: true, bg: "#011627", side: "#01111d", fg: "#d6deeb", accent: "#7e57c2" }, // night-owl
  { dark: false, bg: "#eff1f5", side: "#e6e9ef", fg: "#2b2d42", accent: "#7c2fd6" }, // kennel-light
  { dark: false, bg: "#eff1f5", side: "#e6e9ef", fg: "#4c4f69", accent: "#8839ef" }, // catppuccin-latte
  { dark: false, bg: "#e1e2e7", side: "#d0d5e3", fg: "#3760bf", accent: "#2e7de9" }, // tokyo-night-day
  { dark: false, bg: "#faf4ed", side: "#f2e9e1", fg: "#464261", accent: "#907aa9" }, // rose-pine-dawn
  { dark: false, bg: "#fbf1c7", side: "#f2e5bc", fg: "#3c3836", accent: "#076678" }, // gruvbox-light
  { dark: false, bg: "#fdf6e3", side: "#efebd4", fg: "#5c6a72", accent: "#8da101" }, // everforest-light
  { dark: false, bg: "#f2ecbc", side: "#e5ddb0", fg: "#545464", accent: "#4d699b" }, // kanagawa-lotus
  { dark: false, bg: "#fafafa", side: "#ebebec", fg: "#242529", accent: "#5c78e2" }, // one-light
  { dark: false, bg: "#ffffff", side: "#f6f8fa", fg: "#1f2328", accent: "#0969da" }, // github-light
  { dark: false, bg: "#fcfcfc", side: "#ececed", fg: "#5c6166", accent: "#3b9ee5" }, // ayu-light
  { dark: false, bg: "#fdf6e3", side: "#eee8d5", fg: "#586e75", accent: "#268bd2" }, // solarized-light
];

const S = 15;
const W = 6; // a card's width, along x
const GAP = 0.42; // card to card, along y
const BASE = 2.6;
const SWELL = 3.2;
const SPREAD = 1.3; // how many cards a swell lifts either side
const T = 0.1; // a card's thickness

const height = (k: number, c: number) => BASE + SWELL * Math.exp(-(((k - c) / SPREAD) ** 2));

export function Themes() {
  const [ref, on] = useVisible<SVGSVGElement>();
  const svg = useRef<SVGSVGElement | null>(null);
  const reduce = usePrefersReducedMotion();
  const [over, setOver] = useState(false);
  const centre = useMotionValue(reduce ? -10 : 4);

  // The swell runs front to back and back again while nobody points.
  useEffect(() => {
    if (!on || reduce || over) return;
    const go = animate(centre, [centre.get(), THEMES.length - 1, 0], {
      duration: 9,
      ease: "easeInOut",
      repeat: Infinity,
      repeatType: "loop",
    });
    return () => go.stop();
  }, [on, reduce, over, centre]);

  // Under the pointer, the card nearest it rises.
  const follow = (e: React.PointerEvent) => {
    const m = svg.current?.getScreenCTM();
    if (!m || reduce) return;
    const x = (e.clientX - m.e) / m.a;
    // A card's face starts this far left of the first, per card.
    const k = Math.min(THEMES.length - 1, Math.max(0, (-x + (W / 2) * 0.866 * S) / (0.866 * GAP * S)));
    animate(centre, k, { type: "spring", bounce: 0, duration: 0.45 });
  };

  return (
    <svg
      ref={(el) => {
        svg.current = el;
        ref.current = el;
      }}
      viewBox="-184 -98 278 256"
      className="h-full w-auto max-w-full overflow-visible"
      fill="none"
      strokeWidth={1}
      style={{ "--iso-line": "color-mix(in oklab, var(--muted-foreground) 55%, transparent)" } as React.CSSProperties}
      onPointerEnter={() => setOver(true)}
      onPointerMove={follow}
      onPointerLeave={() => setOver(false)}
    >
      {/* The shelf they stand in. */}
      <polygon
        points={poly(
          [-0.4, -0.4, 0],
          [W + 0.4, -0.4, 0],
          [W + 0.4, (THEMES.length - 1) * GAP + T + 0.4, 0],
          [-0.4, (THEMES.length - 1) * GAP + T + 0.4, 0],
        )}
        fill={FACES[0]}
        stroke={LINE}
        strokeLinejoin="round"
      />
      {THEMES.map((t, k) => (
        <Card key={k} k={k} theme={t} centre={centre} />
      ))}
    </svg>
  );
}

function Card({ k, theme, centre }: { k: number; theme: (typeof THEMES)[number]; centre: MotionValue<number> }) {
  const y = k * GAP;
  const h = useTransform(centre, (c) => height(k, c));
  const top = useTransform(h, (z) => poly([0, y, z], [W, y, z], [W, y + T, z], [0, y + T, z]));
  const side = useTransform(h, (z) => poly([W, y, z], [W, y + T, z], [W, y + T, 0], [W, y, 0]));
  const face = useTransform(h, (z) => poly([0, y + T, z], [W, y + T, z], [W, y + T, 0], [0, y + T, 0]));
  // The window drawn on the face sits in the face's own pixels, from its
  // top left corner: anchored at the foot, raised with the card.
  const lift = useTransform(h, (z) => -z * S);
  const edge = theme.dark ? "rgb(255 255 255 / 0.16)" : "rgb(0 0 0 / 0.18)";
  const fw = W * S;
  const clip = `theme-card-${k}`;
  return (
    <g strokeLinejoin="round">
      <clipPath id={clip}>
        <motion.polygon points={face} />
      </clipPath>
      <motion.polygon points={side} fill={theme.side} stroke={edge} />
      <motion.polygon points={top} fill={theme.side} stroke={edge} />
      <motion.polygon points={face} fill={theme.bg} stroke={edge} />
      <g clipPath={`url(#${clip})`}>
        <g transform={onFront(0, y + T, 0)}>
          <motion.g style={{ y: lift }}>
            {/* A sidebar, the accent, and a few lines of text. */}
            <rect x={0.5} y={0.5} width={fw * 0.3} height={SWELL * S + BASE * S} fill={theme.side} />
            <circle cx={6} cy={7} r={2} fill={theme.accent} />
            <rect x={4.5} y={13} width={fw * 0.2} height={1.6} rx={0.8} fill={theme.fg} opacity={0.4} />
            <rect x={4.5} y={18} width={fw * 0.14} height={1.6} rx={0.8} fill={theme.fg} opacity={0.25} />
            <rect x={fw * 0.36} y={6} width={fw * 0.42} height={1.6} rx={0.8} fill={theme.fg} opacity={0.75} />
            <rect x={fw * 0.36} y={11} width={fw * 0.5} height={1.6} rx={0.8} fill={theme.fg} opacity={0.45} />
            <rect x={fw * 0.36} y={16} width={fw * 0.3} height={1.6} rx={0.8} fill={theme.fg} opacity={0.45} />
            <rect x={fw * 0.36} y={21} width={fw * 0.16} height={1.6} rx={0.8} fill={theme.accent} />
          </motion.g>
        </g>
      </g>
    </g>
  );
}
