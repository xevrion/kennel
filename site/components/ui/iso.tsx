// Isometric line drawings: hairline strokes, faces in the page's own tones
// (so they follow light and dark), dashed lines for edges and drops you
// couldn't see. x runs down-right, y down-left, z straight up.

const S = 15;
export const p = (x: number, y: number, z: number) =>
  `${((x - y) * 0.866 * S).toFixed(1)},${((x + y) * 0.5 * S - z * S).toFixed(1)}`;
export const poly = (...pts: [number, number, number][]) => pts.map(([x, y, z]) => p(x, y, z)).join(" ");

const xy = (x: number, y: number, z: number) => p(x, y, z).split(",").map(Number) as [number, number];

// SVG transforms that lay text flat on a face: on the top (z up), or on a
// front face (one facing down-left, y constant).
export function onTop(x: number, y: number, z: number) {
  const [e, f] = xy(x, y, z);
  return `matrix(0.866 0.5 -0.866 0.5 ${e} ${f})`;
}
export function onFront(x: number, y: number, z: number) {
  const [e, f] = xy(x, y, z);
  return `matrix(0.866 0.5 0 1 ${e} ${f})`;
}

export const LINE = "var(--iso-line)";
const FACES = [
  "color-mix(in oklab, var(--foreground) 7%, var(--background))",
  "var(--background)",
  "color-mix(in oklab, var(--foreground) 3.5%, var(--background))",
];

// A box, drawn with the three faces you can see: top, right and front.
export function Box({
  from: [x0, y0, z0],
  to: [x1, y1, z1],
  dashed = false,
}: {
  from: [number, number, number];
  to: [number, number, number];
  /** A box that isn't there yet: no faces, dashed edges. */
  dashed?: boolean;
}) {
  const faces = dashed ? ["none", "none", "none"] : FACES;
  return (
    <g stroke={LINE} strokeLinejoin="round" strokeDasharray={dashed ? "4 4" : undefined}>
      <polygon fill={faces[0]} points={poly([x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1])} />
      <polygon fill={faces[1]} points={poly([x1, y0, z1], [x1, y1, z1], [x1, y1, z0], [x1, y0, z0])} />
      <polygon fill={faces[2]} points={poly([x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0])} />
    </g>
  );
}

export function Iso({
  viewBox,
  label,
  className = "",
  svgRef,
  children,
}: {
  viewBox: string;
  label: string;
  className?: string;
  svgRef?: React.Ref<SVGSVGElement>;
  children: React.ReactNode;
}) {
  return (
    <svg
      ref={svgRef}
      viewBox={viewBox}
      role="img"
      aria-label={label}
      className={className}
      fill="none"
      strokeWidth={1}
      style={{ "--iso-line": "color-mix(in oklab, var(--muted-foreground) 60%, transparent)" } as React.CSSProperties}
    >
      {children}
    </svg>
  );
}
