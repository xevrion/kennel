// A note written beside a drawing, the way you'd pencil "drag me" next to
// it: a lowercase label and a loose drawn arrow whose tip sits exactly on
// the point you give it (`style.left` / `style.top`, in the drawing's own
// box). It says the drawing can be touched, and goes once you have.
//
//   <Callout dir="up-right" style={{ left: "40%", top: 120 }} shown={fresh}>drag me</Callout>
//
// "up-right": the label sits left of the arrow, which rises to the point.
// "down-left": the label sits right of the arrow, which falls to the point.
// "down-left-long": the label sits above a taller arrow falling to the point.

type Dir = "up-right" | "down-left" | "down-left-long";

// Each arrow's tip, and where the label hangs from the arrow's tail, in px
// from the tip (the anchor).
const ARROWS: Record<
  Dir,
  { w: number; h: number; tip: [number, number]; d: string; head: string; label: React.CSSProperties }
> = {
  "up-right": {
    w: 30,
    h: 26,
    tip: [26, 4],
    d: "M3 23C10 23 20 19 26 4",
    head: "M21.4 7 26 4l1.3 5.4",
    label: { right: 28, top: 19, translate: "0 -50%" },
  },
  "down-left": {
    w: 30,
    h: 26,
    tip: [4, 22],
    d: "M27 3C20 3 10 7 4 22",
    head: "M8.6 19 4 22l-1.3-5.4",
    label: { left: 28, top: -19, translate: "0 -50%" },
  },
  "down-left-long": {
    w: 40,
    h: 88,
    tip: [9, 85],
    d: "M30 2C38 30 28 66 9 85",
    head: "M14.4 84 9 85l.95-5.4",
    label: { left: 29, bottom: 86, translate: "-100% 0" },
  },
};

export function Callout({
  dir,
  shown,
  children,
  className = "",
  style,
  ref,
}: {
  dir: Dir;
  shown: boolean;
  children: React.ReactNode;
  className?: string;
  style?: React.CSSProperties;
  ref?: React.Ref<HTMLSpanElement>;
}) {
  const a = ARROWS[dir];
  return (
    <span
      ref={ref}
      aria-hidden
      data-shown={shown}
      className={`callout pointer-events-none absolute z-10 size-0 text-ash ${className}`}
      style={style}
    >
      <svg
        viewBox={`0 0 ${a.w} ${a.h}`}
        width={a.w}
        height={a.h}
        fill="none"
        stroke="currentColor"
        strokeWidth={1.5}
        strokeLinecap="round"
        strokeLinejoin="round"
        className="absolute max-w-none opacity-70"
        style={{ left: -a.tip[0], top: -a.tip[1] }}
      >
        <path d={a.d} />
        <path d={a.head} />
      </svg>
      <span className="t-label absolute whitespace-nowrap text-ash" style={a.label}>
        {children}
      </span>
    </span>
  );
}
