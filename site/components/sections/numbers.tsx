import { Odometer } from "@/components/numbers/odometer";
import { Section, Wrap } from "@/components/ui/frame";
import { REPO, SECTIONS } from "@/lib/sections";

// 08 Numbers: four measured facts in a ruled row (2 x 2 on phones). The
// digits roll in once, like an odometer. Every number is from the README's
// "Numbers" table, measured by scripts/bench.sh.
// The two "~1" sit first and last, so they never touch: not in the row of
// four, and corner to corner in the 2 x 2.
const NUMBERS = [
  { value: "~1", unit: "s", label: "to the first window" },
  { value: "160", unit: "MB", label: "for kennel and five tabs" },
  { value: "0", label: "hooks in your agents" },
  // 0.6 to 1.2 % across the README's runs.
  { value: "~1", unit: "%", label: "of one core when idle" },
];

export function Numbers() {
  return (
    // A band, like 01: shorter than a full section, no heading.
    <Section {...SECTIONS.numbers} className="pb-[clamp(3rem,6vw,4.5rem)]">
      <Wrap>
        <dl className="grid grid-cols-2 border-y border-rule lg:grid-cols-4">
          {NUMBERS.map((n, i) => (
            <div
              key={n.label}
              className={`flex flex-col-reverse justify-end pt-10 pb-9 sm:pt-14 sm:pb-12 ${i % 2 ? "border-l border-rule pl-5 sm:pl-10" : "pr-5"} ${i > 0 ? "lg:border-l lg:border-rule lg:pl-10" : ""} ${i > 1 ? "border-t border-rule lg:border-t-0" : ""}`}
            >
              <dt className="t-small mt-4 max-w-[28ch] text-smoke">{n.label}</dt>
              <dd className="t-data text-[clamp(2.75rem,1.9rem+3.1vw,4.75rem)] text-chalk">
                <Odometer value={n.value} unit={n.unit} delay={i * 80} />
              </dd>
            </div>
          ))}
        </dl>
        <p className="t-small py-5 text-smoke">
          Measured on one laptop with five shell tabs.{" "}
          <a
            className="rounded-(--radius-key) text-ash underline decoration-rule-hi underline-offset-4 transition-colors duration-(--dur-hover) hover:text-chalk hover:decoration-ash pointer-coarse:py-[13px]"
            href={`${REPO}/blob/main/desktop/README.md#numbers`}
          >
            How, and how to check it yourself
          </a>
          .
        </p>
      </Wrap>
    </Section>
  );
}
