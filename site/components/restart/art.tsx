"use client";

import { useId } from "react";

// The restart demo's two objects, drawn in profile: the plug (prongs to
// the right, the cord leaving its boot on the left) and the socket on the
// wall that it goes into. Neutral graphite with a lit top edge like every
// pane on the page; lamplight only for the plug's power light.
//
// Plug coordinates have the body's centre at 0,0. Its face (where it meets
// the socket) is at x = 24.5, the prong tips at 39, the cord at -36.5.

const RING = "rgb(250 250 250 / 0.16)";

function useIds(...names: string[]) {
  const base = useId().replace(/[^a-zA-Z0-9]/g, "");
  return Object.fromEntries(names.map((n) => [n, `plug${base}${n}`]));
}

export function PlugArt({
  artRef,
  ledRef,
}: {
  artRef: React.Ref<SVGGElement>;
  ledRef: React.Ref<SVGGElement>;
}) {
  const id = useIds("body", "boot", "prong", "glow");
  return (
    <svg viewBox="-42 -23 84 46" width={84} height={46} aria-hidden>
      <defs>
        <linearGradient id={id.body} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#2e2e32" />
          <stop offset="0.5" stopColor="#212124" />
          <stop offset="1" stopColor="#18181a" />
        </linearGradient>
        <linearGradient id={id.boot} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#28282b" />
          <stop offset="1" stopColor="#151517" />
        </linearGradient>
        <linearGradient id={id.prong} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#e6e4dd" />
          <stop offset="0.45" stopColor="#b3b1aa" />
          <stop offset="1" stopColor="#6f6d68" />
        </linearGradient>
        <radialGradient id={id.glow}>
          <stop offset="0" stopColor="#fafafa" stopOpacity="0.55" />
          <stop offset="1" stopColor="#fafafa" stopOpacity="0" />
        </radialGradient>
      </defs>
      <g ref={artRef}>
        {/* prongs */}
        <rect x={22} y={-9} width={17} height={3.5} rx={1.25} fill={`url(#${id.prong})`} />
        <rect x={22} y={5.5} width={17} height={3.5} rx={1.25} fill={`url(#${id.prong})`} />
        {/* boot: the soft taper where the cord leaves */}
        <path
          d="M-20 -9.5 L-33 -5.4 Q-36.5 -4.5 -36.5 0 Q-36.5 4.5 -33 5.4 L-20 9.5 Z"
          fill={`url(#${id.boot})`}
          stroke={RING}
          strokeWidth={1}
          strokeLinejoin="round"
        />
        {/* body */}
        <rect x={-22.5} y={-16.5} width={44} height={33} rx={8.5} fill={`url(#${id.body})`} stroke={RING} strokeWidth={1} />
        <path d="M-15 -15.5 H13" stroke="rgb(255 255 255 / 0.1)" strokeWidth={1} strokeLinecap="round" />
        {/* the face that meets the socket */}
        <rect x={20.5} y={-13.5} width={4} height={27} rx={1.75} fill="#2a2a2e" stroke={RING} strokeWidth={1} />
        {/* grip */}
        <path d="M-16 -7.5v15M-12 -7.5v15M-8 -7.5v15" stroke="rgb(0 0 0 / 0.5)" strokeWidth={1.5} strokeLinecap="round" />
        <path d="M-15 -7v14M-11 -7v14M-7 -7v14" stroke="rgb(255 255 255 / 0.06)" strokeWidth={1} strokeLinecap="round" />
        {/* power light */}
        <rect x={6.5} y={-11.5} width={9} height={3} rx={1.5} fill="#0d0d0e" stroke="rgb(250 250 250 / 0.1)" strokeWidth={1} />
        <g ref={ledRef} className="plug-led-on">
          <circle cx={11} cy={-10} r={9} fill={`url(#${id.glow})`} />
          <rect x={6.5} y={-11.5} width={9} height={3} rx={1.5} fill="#fafafa" />
        </g>
        {/* under the pointer it catches a little more light */}
        <rect x={-22.5} y={-16.5} width={44} height={33} rx={8.5} fill="rgb(255 255 255 / 0.04)" className="plug-sheen" />
      </g>
    </svg>
  );
}

// The socket, 40 x 80: a receptacle on a wall plate. Its face (x = 0.5)
// is where the plug's face stops; the prong slots are at y = 40 +- 7.25.
export function SocketArt({ flashRef }: { flashRef: React.Ref<SVGRectElement> }) {
  const id = useIds("plate", "rec", "wall");
  return (
    <svg width={40} height={80} viewBox="0 0 40 80" aria-hidden>
      <defs>
        <linearGradient id={id.plate} x1="0" y1="0" x2="1" y2="0">
          <stop offset="0" stopColor="#28282c" />
          <stop offset="1" stopColor="#18181a" />
        </linearGradient>
        <linearGradient id={id.rec} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#262629" />
          <stop offset="1" stopColor="#161618" />
        </linearGradient>
        <linearGradient id={id.wall} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#fafafa" stopOpacity="0" />
          <stop offset="0.5" stopColor="#fafafa" stopOpacity="0.12" />
          <stop offset="1" stopColor="#fafafa" stopOpacity="0" />
        </linearGradient>
      </defs>
      {/* the wall it is fixed to */}
      <path d="M31.5 -14 V94" stroke={`url(#${id.wall})`} strokeWidth={1} />
      {/* plate and its two screws */}
      <rect x={17.5} y={0.5} width={14} height={79} rx={4} fill={`url(#${id.plate})`} stroke={RING} strokeWidth={1} />
      <path d="M18.5 4.5 V75.5" stroke="rgb(255 255 255 / 0.07)" strokeWidth={1} strokeLinecap="round" />
      <rect x={14.5} y={8.5} width={3.5} height={6} rx={1.25} fill="#2a2a2e" stroke={RING} strokeWidth={1} />
      <rect x={14.5} y={65.5} width={3.5} height={6} rx={1.25} fill="#2a2a2e" stroke={RING} strokeWidth={1} />
      {/* receptacle */}
      <path
        d="M18 18.5 H7 Q0.5 18.5 0.5 25 V55 Q0.5 61.5 7 61.5 H18"
        fill={`url(#${id.rec})`}
        stroke={RING}
        strokeWidth={1}
      />
      <path d="M7 19.5 H17" stroke="rgb(255 255 255 / 0.08)" strokeWidth={1} strokeLinecap="round" />
      <rect x={0} y={30.5} width={4.5} height={4.5} rx={1} fill="#060607" />
      <rect x={0} y={45} width={4.5} height={4.5} rx={1} fill="#060607" />
      <rect ref={flashRef} x={-1} y={26} width={2} height={28} rx={1} fill="#fafafa" className="plug-flash" />
    </svg>
  );
}
