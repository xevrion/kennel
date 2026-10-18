"use client";

import { Button } from "@/components/ui/button";
import { Keys } from "@/components/ui/keys";

// A pane button for a story demo: its label can change between a few
// phrasings without the button changing width (every phrasing sits in the
// same grid cell; the one showing crossfades in), and it shows its key as
// keycaps. The key itself is bound by whoever owns it (the page's keys, or
// the demo while its section is active), so it is never bound twice.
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
    <Button kind="pane" onClick={onClick} aria-keyshortcuts={keys} className={className}>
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
          <span aria-hidden className="-mr-1 ml-2.5 hidden sm:inline-flex">
            <Keys keys={keys} />
          </span>
        )}
      </span>
    </Button>
  );
}
