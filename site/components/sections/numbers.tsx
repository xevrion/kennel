import { Odometer } from "@/components/numbers/odometer";
import { Dashes, Section } from "@/components/ui/frame";
import { Box, FACES, Iso, LINE, poly } from "@/components/ui/iso";
import { RAILS_WIDE } from "@/lib/rails";
import { REPO, SECTIONS } from "@/lib/sections";

// 08 Numbers: four measured facts in a row of dashed cells (2 x 2 on
// phones), each with a small drawing of what it measures. The digits roll
// in once, like an odometer. Every number is from the README's "Numbers"
// table, measured by scripts/bench.sh.
// The two "~1" sit first and last, so they never touch: not in the row of
// four, and corner to corner in the 2 x 2.
const NUMBERS = [
  { value: "~1", unit: "s", label: "to the first window", art: <FirstWindow /> },
  { value: "160", unit: "MB", label: "for kennel and five tabs", art: <Memory /> },
  { value: "0", label: "hooks in your agents", art: <NoHooks /> },
  // 0.6 to 1.2 % across the README's runs.
  { value: "~1", unit: "%", label: "of one core when idle", art: <Core /> },
];

export function Numbers() {
  return (
    <Section {...SECTIONS.numbers}>
      <div className={RAILS_WIDE}>
        <dl className="grid grid-cols-2 lg:grid-cols-4">
          {NUMBERS.map((n, i) => (
            <div key={n.label} className="relative flex flex-col px-6 pt-6 pb-7 sm:px-10">
              {i % 2 === 0 && <Dashes vertical className="absolute inset-y-0 right-0" />}
              {i === 1 && <Dashes vertical className="absolute inset-y-0 right-0 max-lg:hidden" />}
              {i > 1 && <Dashes className="absolute inset-x-0 top-0 lg:hidden" />}
              <div className="flex h-[72px] items-end justify-end" aria-hidden>
                {n.art}
              </div>
              {/* The label comes first for a dl, and shows last. */}
              <dt className="t-small order-last mt-2 max-w-[28ch] text-smoke">{n.label}</dt>
              <dd className="t-data mt-2 text-[clamp(2.75rem,1.9rem+3.1vw,4.25rem)] text-chalk">
                <Odometer value={n.value} unit={n.unit} delay={i * 80} />
              </dd>
            </div>
          ))}
        </dl>
        <div className="relative px-6 py-4 sm:px-10">
          <Dashes className="absolute inset-x-0 top-0" />
          <p className="t-small text-smoke">
            Measured on one laptop with five shell tabs.{" "}
            <a
              className="rounded-(--radius-key) text-ash underline decoration-rule-hi underline-offset-4 transition-colors duration-(--dur-hover) hover:text-chalk hover:decoration-ash pointer-coarse:py-[13px]"
              href={`${REPO}/blob/main/desktop/README.md#numbers`}
            >
              How, and how to check it yourself
            </a>
            .
          </p>
        </div>
      </div>
    </Section>
  );
}

const ART = "h-[72px] w-auto";

// kennel's window, up off its dashed footprint.
function FirstWindow() {
  return (
    <Iso viewBox="-56 -40 138 118" label="" className={ART}>
      <g stroke={LINE} strokeDasharray="3 3">
        <polygon points={poly([0, 0, 0], [6, 0, 0], [6, 4, 0], [0, 4, 0])} />
        <polyline points={poly([0, 4, 2], [0, 4, 0])} />
        <polyline points={poly([6, 4, 2], [6, 4, 0])} />
        <polyline points={poly([6, 0, 2], [6, 0, 0])} />
      </g>
      <Box from={[0, 0, 2]} to={[6, 4, 2.35]} />
      <g stroke={LINE}>
        <polyline points={poly([0.2, 0.7, 2.35], [5.8, 0.7, 2.35])} />
        <polyline points={poly([1.6, 0.7, 2.35], [1.6, 3.8, 2.35])} />
      </g>
      <g stroke="var(--foreground)" strokeLinecap="round" strokeWidth={1.4}>
        <polyline points={poly([2.1, 1.4, 2.35], [4.4, 1.4, 2.35])} />
        <polyline points={poly([2.1, 2.0, 2.35], [3.6, 2.0, 2.35])} />
      </g>
    </Iso>
  );
}

// A memory stick on its edge, its chips on the front.
function Memory() {
  return (
    <Iso viewBox="-10 -40 118 106" label="" className={ART}>
      <Box from={[0, 0, 0]} to={[8, 0.25, 2.4]} />
      {[0.5, 2.4, 4.3, 6.2].map((x) => (
        <Box key={x} from={[x, 0.25, 0.7]} to={[x + 1.3, 0.45, 1.9]} />
      ))}
      <g stroke={LINE}>
        {Array.from({ length: 14 }, (_, i) => 0.3 + i * 0.55).map((x) => (
          <polyline key={x} points={poly([x, 0.25, 0], [x, 0.25, 0.35])} />
        ))}
      </g>
    </Iso>
  );
}

// An agent's block, and the hook that isn't on it.
function NoHooks() {
  return (
    <Iso viewBox="-44 -72 88 120" label="" className={ART}>
      <Box from={[0, 0, 0]} to={[3, 3, 2]} />
      <path d="M 0 -63 V -40 a 7 7 0 0 1 -14 0 v -4" stroke={LINE} strokeDasharray="3 3" strokeLinecap="round" />
      <circle cx={0} cy={-66} r={3} stroke={LINE} strokeDasharray="2 2" />
    </Iso>
  );
}

// A processor: its cores on top, one barely lit.
function Core() {
  return (
    <Iso viewBox="-74 -10 148 96" label="" className={ART}>
      <Box from={[0, 0, 0]} to={[5, 5, 0.4]} />
      <g stroke={LINE}>
        {[1, 2, 3, 4].map((t) => (
          <g key={t}>
            <polyline points={poly([t, 5, 0.1], [t, 5.5, 0.1])} />
            <polyline points={poly([5, t, 0.1], [5.5, t, 0.1])} />
          </g>
        ))}
      </g>
      {[0, 1].flatMap((r) =>
        [0, 1].map((c) => {
          const x = 1 + c * 1.6;
          const y = 1 + r * 1.6;
          return (
            <polygon
              key={`${r}${c}`}
              points={poly([x, y, 0.4], [x + 1.4, y, 0.4], [x + 1.4, y + 1.4, 0.4], [x, y + 1.4, 0.4])}
              stroke={LINE}
              fill={FACES[1]}
            />
          );
        }),
      )}
      <polygon points={poly([1, 1, 0.4], [1.18, 1, 0.4], [1.18, 2.4, 0.4], [1, 2.4, 0.4])} fill="var(--foreground)" />
    </Iso>
  );
}
