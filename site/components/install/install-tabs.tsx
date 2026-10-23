"use client";

import { useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import { Arrow, GitHubMark } from "@/components/ui/arrow";
import { CopyCommand } from "@/components/ui/copy-command";
import { LitMark } from "@/components/ui/frame";
import { StatusMark } from "@/components/ui/marks";
import { INSTALL, REPO } from "@/lib/sections";

// The install box: a tab per system, labelled like kennel's own tab list
// (a lit mark where it is ready, an asleep ring where it is in testing),
// with a 2px porchlight underline that slides to the selected tab. Arrow
// keys move between tabs (WAI-ARIA tabs, automatic activation).

const SYSTEMS = [
  { id: "linux", ready: true },
  { id: "macos", ready: false },
  { id: "windows", ready: false },
] as const;
type System = (typeof SYSTEMS)[number]["id"];

const HEAD: Record<Exclude<System, "linux">, string> = {
  macos: "In testing. No build yet.",
  windows: "In testing. A test build is out.",
};

const NOTE: Record<Exclude<System, "linux">, string> = {
  macos: "Written and type-checked, but it hasn't run on a Mac yet. It needs a tester.",
  windows: "It's on the releases page, for people happy to try it on a real PC and say what breaks.",
};

// The visitor's system, so a Mac visitor lands on the Mac tab and reads the
// truth about it. The server can't know, so it renders linux. A phone or a
// tablet can't run kennel (an iPhone says "Mac OS X", Android says "Linux"),
// so it gets the tab that is ready today: what a computer would need.
function guess(): System {
  const p = `${navigator.userAgent} ${navigator.platform}`.toLowerCase();
  if (/iphone|ipad|android|mobile/.test(p)) return "linux";
  if (p.includes("mac")) return "macos";
  if (p.includes("win")) return "windows";
  return "linux";
}
const never = () => () => {};

export function InstallTabs() {
  const guessed = useSyncExternalStore(never, guess, () => "linux" as System);
  const [picked, setPicked] = useState<System | null>(null);
  const system = picked ?? guessed;
  const moved = picked !== null; // no slide until someone picks a tab
  const tabs = useRef<(HTMLButtonElement | null)[]>([]);
  const bar = useRef<HTMLSpanElement>(null);
  const index = SYSTEMS.findIndex((s) => s.id === system);

  // Place the underline under the selected tab with a transform (no layout
  // animation), and again when fonts or the box change size.
  useLayoutEffect(() => {
    const place = () => {
      const t = tabs.current[index];
      if (!t || !bar.current) return;
      bar.current.style.transform = `translateX(${t.offsetLeft + 12}px) scaleX(${t.offsetWidth - 24})`;
    };
    place();
    const ro = new ResizeObserver(place);
    tabs.current.forEach((t) => t && ro.observe(t));
    return () => ro.disconnect();
  }, [index]);

  const select = (i: number) => {
    const n = (i + SYSTEMS.length) % SYSTEMS.length;
    setPicked(SYSTEMS[n].id);
    tabs.current[n]?.focus();
  };

  const onKey = (e: React.KeyboardEvent) => {
    const keys: Record<string, number> = { ArrowRight: index + 1, ArrowLeft: index - 1, Home: 0, End: SYSTEMS.length - 1 };
    if (e.key in keys) {
      e.preventDefault();
      select(keys[e.key]);
    }
  };

  return (
    <div className="mx-auto w-full max-w-[640px]">
      <div className="panel">
        {/* Padded so each tab's mark starts on the panel's content edge
            (12px, 24px from sm), the same line as the command below. */}
        <div role="tablist" aria-label="your system" className="relative flex h-12 items-center gap-1 border-b border-rule sm:px-3" onKeyDown={onKey}>
          {SYSTEMS.map((s, i) => {
            const on = s.id === system;
            return (
              <button
                key={s.id}
                ref={(el) => {
                  tabs.current[i] = el;
                }}
                type="button"
                role="tab"
                id={`install-tab-${s.id}`}
                aria-selected={on}
                aria-controls={`install-panel-${s.id}`}
                tabIndex={on ? 0 : -1}
                onClick={() => select(i)}
                className={`press focus-inset t-label relative flex h-8 items-center gap-2 rounded-(--radius-control) px-3 pointer-coarse:h-11 ${on ? "text-chalk" : "text-smoke hover:text-ash"}`}
              >
                {/* One box for both marks, so the names after them line up. */}
                <span className="flex w-2.5 flex-none justify-center">
                  {s.ready ? <LitMark lit size={8} /> : <StatusMark status="asleep" label={false} size="sm" />}
                </span>
                {s.id}
              </button>
            );
          })}
          <span
            ref={bar}
            aria-hidden
            className={`absolute bottom-[-1px] left-0 h-[2px] w-px origin-left bg-porch ${moved ? "transition-transform duration-(--dur-wake) ease-(--ease-ui)" : ""}`}
          />
        </div>

        {SYSTEMS.map((s) => (
          <div
            key={s.id}
            role="tabpanel"
            id={`install-panel-${s.id}`}
            aria-labelledby={`install-tab-${s.id}`}
            hidden={s.id !== system}
            className="min-h-[164px] p-3 sm:p-6"
          >
            {s.id === "linux" ? (
              <div className="animate-[fade_120ms_ease-out_both]">
                {/* The whole line, wrapped at its spaces, instead of a cut-off
                    scroll. Inside the box it is a field sunk into the panel
                    (night, one hairline, no lit top edge), not a second card. */}
                <CopyCommand
                  command={INSTALL}
                  wrap
                  label="copy the install command"
                  className="gap-2.5! rounded-(--radius-control) bg-night pl-3.5! shadow-[inset_0_0_0_1px_var(--rule)] max-sm:text-[12px]"
                />
                <p className="t-small mt-4 max-w-[60ch] text-smoke">
                  Checked against its SHA-256, installed for your user, no sudo. Packages are on the{" "}
                  <a
                    className="rounded-(--radius-key) text-ash underline decoration-rule-hi underline-offset-4 transition-colors duration-(--dur-hover) hover:text-chalk hover:decoration-ash pointer-coarse:py-[13px]"
                    href={`${REPO}/releases/latest`}
                  >
                    releases page
                  </a>
                  .
                </p>
              </div>
            ) : (
              <div className="grid min-h-[116px] animate-[fade_120ms_ease-out_both] grid-cols-[12px_1fr] content-center gap-x-3">
                <span className="flex h-[23px] items-center">
                  <StatusMark status="asleep" size="md" label={false} />
                </span>
                <p className="text-[15px] font-medium text-chalk">{HEAD[s.id]}</p>
                <p className="t-small col-start-2 mt-0.5 text-smoke">{NOTE[s.id]}</p>
                <a
                  href={REPO}
                  className="press group/gh col-start-2 mt-3 -ml-1 inline-flex h-8 w-fit items-center gap-2 rounded-(--radius-control) px-1 text-[14px] text-ash hover:text-chalk pointer-coarse:h-11"
                >
                  <GitHubMark className="size-3.5" />
                  follow along on GitHub
                  {/* It leaves the page, so it nudges the way it points. */}
                  <span className="transition-transform duration-150 ease-(--ease-ui) group-hover/gh:translate-x-[1.5px] group-hover/gh:-translate-y-[1.5px]">
                    <Arrow dir="up-right" className="size-3.5" />
                  </span>
                </a>
              </div>
            )}
          </div>
        ))}
      </div>
    </div>
  );
}
