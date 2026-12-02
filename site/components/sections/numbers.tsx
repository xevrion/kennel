import { Odometer } from "@/components/numbers/odometer";
import { Dashes, Section } from "@/components/ui/frame";
import { RAILS_WIDE } from "@/lib/rails";
import { REPO, SECTIONS } from "@/lib/sections";

// 08 Numbers: four measured facts in a row of dashed cells (2 x 2 on
// phones). The digits roll in once, like an odometer. Every number is from
// the README's "Numbers" table, measured on Linux by scripts/bench.sh.
// They stay Linux only: a Mac's memory is its physical footprint, not PSS,
// so it never sits beside the 160.
// The two "~1" sit first and last, so they never touch: not in the row of
// four, and corner to corner in the 2 x 2.
const NUMBERS = [
  { value: "~1", unit: "s", label: "to the first window" },
  { value: "160", unit: "MB", label: "for Kennel and five shell tabs" },
  { value: "0", label: "hooks in your agents" },
  // 0.6 to 1.2 % across the README's runs.
  { value: "~1", unit: "%", label: "of one core when idle" },
];

export function Numbers() {
  return (
    <Section {...SECTIONS.numbers}>
      <div className={RAILS_WIDE}>
        <dl className="grid grid-cols-2 lg:grid-cols-4">
          {NUMBERS.map((n, i) => (
            <div key={n.label} className="relative flex flex-col px-6 pt-8 pb-8 sm:px-10 sm:pt-10">
              {i % 2 === 0 && <Dashes vertical className="absolute inset-y-0 right-0" />}
              {i === 1 && <Dashes vertical className="absolute inset-y-0 right-0 max-lg:hidden" />}
              {i > 1 && <Dashes className="absolute inset-x-0 top-0 lg:hidden" />}
              {/* The label comes first for a dl, and shows last. */}
              <dt className="t-small order-last mt-2 max-w-[28ch] text-smoke">{n.label}</dt>
              <dd className="t-data text-[clamp(2.75rem,1.9rem+3.1vw,4.25rem)] text-chalk">
                <Odometer value={n.value} unit={n.unit} delay={i * 80} />
              </dd>
            </div>
          ))}
        </dl>
        <div className="relative px-6 py-4 sm:px-10">
          <Dashes className="absolute inset-x-0 top-0" />
          <p className="t-small text-smoke">
            Measured with scripts/bench.sh on one Linux laptop (Fedora 43, i7-14700HX) with five shell tabs, on 2026-10-17, and not measured again since; memory is PSS. On a MacBook Pro (Apple M6), measured by hand on 2026-12-01 with five shell tabs: 0.28 seconds to the first frame (0.50 on a busy machine) and 0.34% of one core when idle. Waking a tab costs Kennel about 20 milliseconds there, with undo off; the rest is your agent starting up. A Mac&apos;s memory is measured another way, so it is only in the guide. Settings › About shows your own: Kennel&apos;s memory, CPU and start time, and each tab&apos;s memory
            (that card is not yet tried on a screen).{" "}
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
