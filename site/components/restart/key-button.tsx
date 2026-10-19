"use client";

import { Button } from "@/components/ui/button";
import { Keys } from "@/components/ui/keys";

// A story demo's one button: porchlight, because it is the one thing to do
// in that drawing (BRAND.md, "Porchlight"). Its label can change between a
// few phrasings without the button changing width (every phrasing sits in
// the same grid cell; the one showing crossfades in), and it shows its key
// as keycaps. The key itself is bound by whoever owns it (the page's keys,
// or the demo while its section is active), so it is never bound twice.
export function KeyButton({
  labels,
  showing = 0,
  keys,
  onClick,
  className = "",
}: {
  labels: string[];
  showing?: number;
  keys?: string;
  onClick: () => void;
  className?: string;
}) {
  return (
    // A finger gets the full 44px; the keycaps stay off a touch screen,
    // where no key can be pressed (a phone held sideways is wide enough to
    // pass the sm test).
    <Button
      kind="porch"
      onClick={onClick}
      aria-keyshortcuts={keys}
      className={`pointer-coarse:h-11 pointer-coarse:px-4 pointer-coarse:text-[15px] ${className}`}
    >
      <span className="inline-flex items-center">
        <span className="grid text-left">
          {labels.map((label, i) => (
            <span
              key={label}
              aria-hidden={i !== showing}
              className="[grid-area:1/1] transition-[opacity,filter] duration-200 ease-(--ease-ui)"
              style={i === showing ? undefined : { opacity: 0, filter: "blur(2px)" }}
            >
              {label}
            </span>
          ))}
        </span>
        {keys && (
          <span aria-hidden className="-mr-1 ml-2.5 hidden sm:inline-flex pointer-coarse:hidden">
            <Keys keys={keys} tone="porch" />
          </span>
        )}
      </span>
    </Button>
  );
}
