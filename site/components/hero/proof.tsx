"use client";

import { StarIcon } from "@/components/download/download";
import { Dashes } from "@/components/ui/frame";
import { REPO } from "@/lib/sections";
import { formatStars, useStars } from "@/lib/stars";

// Under the hero's window, what can be checked instead of who uses it:
// open source, native, the measured figures with the day they were
// measured, nothing sent anywhere, and the stars once GitHub says. A row
// of dashed cells in the numbers' language, quieter: mono figure, one line
// under it. Every figure is from the README's "Numbers" (desktop/README.md),
// measured by scripts/bench.sh, and the download size is read from the
// 0.1.0 release's .tar.xz; change them there and here together.

const FACTS = [
  { value: "MIT", label: "Free and open source" },
  { value: "Rust", label: "Native, no browser engine" },
  { value: "23 MB", label: "Linux download, .tar.xz" },
  { value: "~160 MB", label: "With five shell tabs open" },
  { value: "~1 s", label: "To the first window" },
  { value: "0", label: "Connections it opens: nothing leaves your machine" },
];

export function Proof() {
  const stars = useStars();
  return (
    <div className="relative mt-12 w-full text-left lg:mt-14">
      <Dashes className="absolute inset-x-0 top-0" />
      <dl className="grid grid-cols-2 sm:grid-cols-3 lg:grid-cols-6">
        {FACTS.map((f, i) => (
          <div key={f.value} className="relative flex flex-col px-4 py-5 sm:px-6">
            {/* Dashes between cells: every second on phones, every third
                on tablets, all but the last on a laptop. */}
            <Dashes
              vertical
              className={`absolute inset-y-0 right-0 ${i % 2 === 1 ? "max-sm:hidden" : ""} ${i % 3 === 2 ? "sm:max-lg:hidden" : ""} ${i === FACTS.length - 1 ? "lg:hidden" : ""}`}
            />
            {i >= 2 && <Dashes className={`absolute inset-x-0 top-0 lg:hidden ${i < 3 ? "sm:hidden" : ""}`} />}
            <dt className="t-small order-last mt-1.5 text-smoke">{f.label}</dt>
            <dd className="t-data text-[clamp(1.375rem,1.1rem+0.7vw,1.75rem)] text-chalk">{f.value}</dd>
          </div>
        ))}
      </dl>
      <p className="t-small relative flex flex-wrap items-center gap-x-3 gap-y-1 px-4 py-3 text-smoke sm:px-6">
        <Dashes className="absolute inset-x-0 top-0" />
        <span>
          Measured with scripts/bench.sh on one Linux laptop on 2026-10-17; the download size is 0.1.0&apos;s.
        </span>
        {stars ? (
          <a
            href={REPO}
            className="dl-fade inline-flex items-center gap-1 text-ash transition-colors duration-(--dur-hover) hover:text-chalk"
          >
            <StarIcon className="size-3" />
            <span className="font-mono tabular-nums">{formatStars(stars)}</span> stars on GitHub
          </a>
        ) : null}
      </p>
    </div>
  );
}
