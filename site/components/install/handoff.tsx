"use client";

import { useEffect, useRef, useState } from "react";
import { GitHubMark } from "@/components/ui/arrow";
import { Button } from "@/components/ui/button";
import { REPO } from "@/lib/sections";

// On a phone or a tablet kennel can't be installed: it is a desktop app.
// So there the first thing to do is send yourself the link, to open it on
// the computer later. The share sheet when the browser has one; otherwise
// (most in-app browsers) the link is copied, and the button says so for a
// moment: the label crossfades with a 2px blur and the share icon turns
// into the porch check, like the copy button's.
//
// Shown only under a finger (`pointer-coarse`), so a laptop with a touch
// screen but a mouse still gets the install command. Pane and quiet only:
// the nav's "get kennel" stays the one porchlight button.

const TEXT = "Every Claude Code and Codex session in one window.";

export function Handoff({ className = "" }: { className?: string }) {
  const [copied, setCopied] = useState(false);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);

  const copy = async (url: string) => {
    try {
      await navigator.clipboard.writeText(url);
    } catch {
      return;
    }
    setCopied(true);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setCopied(false), 1600);
  };

  const send = async () => {
    const url = location.origin;
    if (typeof navigator.share === "function") {
      try {
        await navigator.share({ title: "kennel", text: TEXT, url });
        return;
      } catch (e) {
        // Closing the share sheet is a choice, not a failure.
        if (e instanceof DOMException && e.name === "AbortError") return;
      }
    }
    await copy(url);
  };

  const fade = "[grid-area:1/1] transition-[opacity,filter] duration-200 ease-(--ease-ui)";
  const off = { opacity: 0, filter: "blur(2px)" };
  const icon = "absolute inset-0 m-auto size-4 transition-[transform,opacity,filter] duration-200 ease-[cubic-bezier(0.2,0,0,1)]";
  const iconOff = { transform: "scale(.25)", opacity: 0, filter: "blur(4px)" };

  return (
    <div className={`hidden pointer-coarse:block ${className}`}>
      <p className="t-title text-chalk">kennel runs on your computer.</p>
      <p className="t-small mt-1.5 max-w-[44ch] text-ash">
        It&rsquo;s a desktop app: Linux today, macOS and Windows in testing. Send yourself the link and open it there.
      </p>
      <div className="mt-5 flex flex-wrap items-center gap-x-4 gap-y-2">
        <Button
          kind="pane"
          size="lg"
          onClick={send}
          icon={
            <span aria-hidden className="relative -ml-0.5 size-4 flex-none">
              {/* Share: a tray with a stroke rising out of it. */}
              <svg
                viewBox="0 0 16 16"
                fill="none"
                stroke="currentColor"
                strokeWidth={1.5}
                strokeLinecap="round"
                strokeLinejoin="round"
                className={icon}
                style={copied ? iconOff : undefined}
              >
                <path d="M5.5 6.5H4.25a1 1 0 0 0-1 1v5.25a1 1 0 0 0 1 1h7.5a1 1 0 0 0 1-1V7.5a1 1 0 0 0-1-1H10.5M8 9.5V1.75M5.25 4.25 8 1.5l2.75 2.75" />
              </svg>
              <svg
                viewBox="0 0 16 16"
                fill="none"
                stroke="currentColor"
                strokeWidth={1.75}
                strokeLinecap="round"
                strokeLinejoin="round"
                className={`${icon} text-porch`}
                style={copied ? undefined : iconOff}
              >
                <path d="m3.5 8.5 3 3 6-7" />
              </svg>
            </span>
          }
        >
          {/* Both labels share one cell, so the button keeps its width. */}
          <span className="grid text-left">
            <span aria-hidden={copied} className={fade} style={copied ? off : undefined}>
              send me the link
            </span>
            <span aria-hidden={!copied} className={fade} style={copied ? undefined : off}>
              link copied
            </span>
          </span>
        </Button>
        <a
          href={REPO}
          className="press inline-flex h-11 items-center gap-2 rounded-(--radius-control) px-1.5 text-[15px] font-medium text-ash hover:text-chalk"
        >
          <GitHubMark className="size-4" />
          star on GitHub
        </a>
      </div>
      <span className="sr-only" aria-live="polite">
        {copied ? "link copied to the clipboard" : ""}
      </span>
    </div>
  );
}
