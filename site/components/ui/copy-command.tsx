"use client";

import { useEffect, useRef, useState } from "react";

// Copies `text`, and says so for 1.6 s.
export function useCopy(text: string) {
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      return;
    }
    setCopied(true);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setCopied(false), 1600);
  };
  return [copied, copy] as const;
}

// The copy icon, crossfading to a check while `copied`.
export function CopyIcon({
  copied,
  className = "size-4",
  check = "text-porch",
}: {
  copied: boolean;
  className?: string;
  /** The check's color. */
  check?: string;
}) {
  const icon = `absolute inset-0 m-auto ${className} transition-[transform,opacity,filter] duration-200 ease-[cubic-bezier(0.2,0,0,1)]`;
  return (
    <>
      <svg
        viewBox="0 0 16 16"
        fill="none"
        stroke="currentColor"
        strokeWidth={1.5}
        className={icon}
        style={{ transform: copied ? "scale(.25)" : "none", opacity: copied ? 0 : 1, filter: copied ? "blur(4px)" : "none" }}
        aria-hidden
      >
        <rect x="5.25" y="5.25" width="8" height="8" rx="1.75" />
        <path d="M10.75 5.25v-1.5a1.5 1.5 0 0 0-1.5-1.5h-5a1.5 1.5 0 0 0-1.5 1.5v5a1.5 1.5 0 0 0 1.5 1.5h1.5" />
      </svg>
      <svg
        viewBox="0 0 16 16"
        fill="none"
        stroke="currentColor"
        strokeWidth={1.75}
        strokeLinecap="round"
        strokeLinejoin="round"
        className={`${icon} ${check}`}
        style={{ transform: copied ? "none" : "scale(.25)", opacity: copied ? 1 : 0, filter: copied ? "none" : "blur(4px)" }}
        aria-hidden
      >
        <path d="m3.5 8.5 3 3 6-7" />
      </svg>
    </>
  );
}
