"use client";

import { useEffect, useRef, useState } from "react";

// A command you can copy: a prompt, the command in mono, and a copy button
// whose icon crossfades to a check (scale .25 to 1, blur 4px to 0) and back
// after 1.6 s.
//
// `wrap` shows the whole command on as many lines as it needs instead of
// one line that scrolls: it breaks at spaces, keeps `&&` with the word
// before it, and indents the lines after the first like a shell would.
export function CopyCommand({
  command,
  label = "copy the command",
  wrap = false,
  className = "",
}: {
  command: string;
  label?: string;
  wrap?: boolean;
  className?: string;
}) {
  const [copied, copy] = useCopy(command);
  // On a phone a wrapped command drops the prompt and the indent: the
  // longest piece (the repo URL) only just fits the width as it is.
  const line = wrap ? "py-[7px] leading-[1.65]" : "";
  return (
    <div className={`panel flex gap-3 pr-1.5 pl-4 ${wrap ? "min-h-12 items-start py-1.5" : "h-12 items-center"} ${className}`}>
      <span aria-hidden className={`t-code text-smoke select-none ${wrap ? `${line} max-sm:hidden` : ""}`}>
        $
      </span>
      <code
        className={`t-code min-w-0 flex-1 text-chalk ${
          wrap
            ? `${line} whitespace-normal [overflow-wrap:anywhere] sm:-indent-[2ch] sm:pl-[2ch]`
            : "overflow-x-auto whitespace-nowrap [scrollbar-width:none]"
        }`}
      >
        {wrap ? command.replaceAll(" && ", " && ") : command}
      </code>
      <button
        type="button"
        onClick={copy}
        aria-label={copied ? "copied" : label}
        // The ::before grows the hit area to 44px without moving anything.
        className="press relative size-9 flex-none rounded-(--radius-control) text-ash before:absolute before:-inset-1 before:content-[''] hover:bg-pane hover:text-chalk"
      >
        <CopyIcon copied={copied} />
      </button>
      <span className="sr-only" aria-live="polite">
        {copied ? "copied to the clipboard" : ""}
      </span>
    </div>
  );
}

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
