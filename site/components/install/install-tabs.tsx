"use client";

import { motion } from "motion/react";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { Arrow, GitHubMark } from "@/components/ui/arrow";
import { CopyIcon, useCopy } from "@/components/ui/copy-command";
import { StatusMark } from "@/components/ui/marks";
import { INSTALL, REPO } from "@/lib/sections";
import { usePrefersReducedMotion, useSeen } from "@/lib/use-visible";

// The install box, as a terminal window in kennel's own colours (kennel dark,
// or kennel light with the page): its tabs in the title bar, one per
// system, marked like kennel's tab list (lit where it is ready, an asleep
// ring where it is in testing). On linux the command types itself once as
// it comes into view, with a copy button beside it, and what the installer
// promises follows as comments. Arrow keys move between the tabs (WAI-ARIA
// tabs, automatic activation).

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

// kennel dark in the dark, kennel light in the light (desktop/src/ui/palettes.rs).
const COLOURS =
  "[--k-bg:#eff1f5] [--k-side:#e6e9ef] [--k-fg:#2b2d42] [--k-muted:#4c4f69] [--k-accent:#7c2fd6] [--k-ok:#2f8a1e] [--k-line:rgb(0_0_0/0.1)] " +
  "dark:[--k-bg:#141415] dark:[--k-side:#0e0e0f] dark:[--k-fg:#edece7] dark:[--k-muted:#a4a39d] dark:[--k-accent:#ffa21a] dark:[--k-ok:#7ed9a0] dark:[--k-line:rgb(255_255_255/0.09)]";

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
  const tabs = useRef<(HTMLButtonElement | null)[]>([]);
  const index = SYSTEMS.findIndex((s) => s.id === system);
  const [copied, copy] = useCopy(INSTALL);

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
    <div
      className={`mx-auto w-full max-w-[640px] overflow-hidden rounded-[14px] bg-(--k-bg) text-(--k-fg) shadow-[0_0_0_1px_var(--k-line),0_24px_60px_-28px_rgb(0_0_0/0.55)] ${COLOURS}`}
    >
      {/* The title bar: the window's three lights, then a tab per system. */}
      <div className="flex h-11 items-center gap-3 bg-(--k-side) pr-2 pl-4 shadow-[inset_0_-1px_0_var(--k-line)]">
        <span aria-hidden className="flex gap-1.5 max-sm:hidden">
          {[0, 1, 2].map((i) => (
            <span key={i} className="size-2.5 rounded-full bg-(--k-fg) opacity-15" />
          ))}
        </span>
        <div role="tablist" aria-label="your system" className="flex items-center gap-1 sm:ml-2" onKeyDown={onKey}>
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
                className={`press focus-inset relative flex h-8 items-center gap-2 rounded-[8px] px-3 font-term text-[12.5px] transition-colors duration-(--dur-hover) pointer-coarse:h-11 ${
                  on ? "text-(--k-fg)" : "text-(--k-muted) hover:text-(--k-fg)"
                }`}
              >
                {on && (
                  <motion.span
                    layoutId="install-tab"
                    aria-hidden
                    className="absolute inset-0 rounded-[8px] bg-(--k-bg) shadow-[0_0_0_1px_var(--k-line)]"
                    transition={{ type: "spring", bounce: 0, duration: 0.35 }}
                  />
                )}
                {/* One box for both marks, so the names after them line up. */}
                <span className="relative flex w-2.5 flex-none justify-center">
                  {s.ready ? (
                    <span className="size-2 rounded-full bg-(--k-accent)" />
                  ) : (
                    <StatusMark status="asleep" label={false} size="sm" />
                  )}
                </span>
                <span className="relative">{s.id}</span>
              </button>
            );
          })}
        </div>
        {/* Copying lives in the title bar, so the command has the whole line. */}
        {system === "linux" && (
          <>
            <button
              type="button"
              onClick={copy}
              aria-label={copied ? "copied" : "copy the install command"}
              className={`press relative ml-auto flex h-8 flex-none items-center gap-2 rounded-[8px] px-2 font-term sm:pr-3 sm:pl-2.5 text-[12.5px] transition-colors duration-(--dur-hover) ${
                copied ? "bg-(--k-ok)/15 text-(--k-ok)" : "bg-(--k-fg)/[0.07] text-(--k-fg) hover:bg-(--k-fg)/[0.12]"
              }`}
            >
              <span className="relative size-4">
                <CopyIcon copied={copied} className="size-3.5" check="text-(--k-ok)" />
              </span>
              <span className="grid max-sm:hidden">
                <span className={`[grid-area:1/1] transition-opacity duration-150 ${copied ? "opacity-0" : ""}`}>copy</span>
                <span className={`[grid-area:1/1] transition-opacity duration-150 ${copied ? "" : "opacity-0"}`}>copied</span>
              </span>
            </button>
            <span className="sr-only" aria-live="polite">
              {copied ? "copied to the clipboard" : ""}
            </span>
          </>
        )}
      </div>

      {SYSTEMS.map((s) => (
        <div
          key={s.id}
          role="tabpanel"
          id={`install-panel-${s.id}`}
          aria-labelledby={`install-tab-${s.id}`}
          hidden={s.id !== system}
          className="min-h-[158px] px-4 pt-4 pb-4 font-term text-[13px] leading-[1.7] sm:px-5"
        >
          {s.id === "linux" ? <Linux /> : <Testing system={s.id} />}
        </div>
      ))}
    </div>
  );
}

// The command, typed once as it comes into view, and what it promises.
function Linux() {
  const [ref, seen] = useSeen<HTMLDivElement>();
  const reduce = usePrefersReducedMotion();
  const [n, setN] = useState(0);
  const typed = reduce ? INSTALL.length : n;
  const done = typed >= INSTALL.length;

  useEffect(() => {
    if (!seen || reduce || n >= INSTALL.length) return;
    const t = setTimeout(() => setN((x) => x + 1), n === 0 ? 350 : 22);
    return () => clearTimeout(t);
  }, [seen, reduce, n]);

  return (
    <div ref={ref} className="animate-[fade_120ms_ease-out_both]">
      {/* The prompt and the command. The whole command is always there
          (for selecting and for screen readers); what isn't typed yet is
          just not shown. */}
      <div className="flex items-start gap-3 rounded-[10px] bg-(--k-side) px-3.5 py-2.5 shadow-[inset_0_0_0_1px_var(--k-line)]">
        <span aria-hidden className="text-(--k-accent) select-none max-sm:hidden">
          $
        </span>
        <code className="min-w-0 flex-1 text-[13.5px] [overflow-wrap:anywhere] text-(--k-fg)">
          {INSTALL.slice(0, typed)}
          {!done && <span aria-hidden className="ml-px inline-block h-[1.1em] w-[0.6em] translate-y-[0.18em] bg-(--k-fg)" />}
          <span className="opacity-0">{INSTALL.slice(typed)}</span>
        </code>
      </div>

      {/* What it promises, as comments under the command. */}
      <ul className="mt-3.5 flex flex-col gap-0.5 pl-0.5 text-[12.5px] text-(--k-muted)">
        {["checked against its SHA-256", "installed for your user, no sudo"].map((line, i) => (
          <li
            key={line}
            className="flex items-center gap-2.5 transition-[opacity,translate] duration-300"
            style={{ opacity: done ? 1 : 0, translate: done ? "0 0" : "0 3px", transitionDelay: `${150 + i * 90}ms` }}
          >
            <Check />
            {line}
          </li>
        ))}
        <li
          className="flex items-center gap-2.5 transition-[opacity,translate] duration-300"
          style={{ opacity: done ? 1 : 0, translate: done ? "0 0" : "0 3px", transitionDelay: "330ms" }}
        >
          <Check />
          <span>
            packages on the{" "}
            <a
              className="rounded-(--radius-key) text-(--k-fg) underline decoration-(--k-muted)/50 underline-offset-4 hover:decoration-(--k-fg) pointer-coarse:py-[13px]"
              href={`${REPO}/releases/latest`}
            >
              releases page
            </a>
          </span>
        </li>
      </ul>
    </div>
  );
}

function Check() {
  return (
    <svg
      viewBox="0 0 12 12"
      className="size-3 flex-none text-(--k-ok)"
      fill="none"
      stroke="currentColor"
      strokeWidth={1.6}
      aria-hidden
    >
      <path d="M2.5 6.2 5 8.5l4.5-5" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

// macos and windows: where they are, and where to follow them.
function Testing({ system }: { system: Exclude<System, "linux"> }) {
  return (
    <div className="grid min-h-[126px] animate-[fade_120ms_ease-out_both] grid-cols-[12px_1fr] content-center gap-x-3 font-sans">
      <span className="flex h-[23px] items-center">
        <StatusMark status="asleep" size="md" label={false} />
      </span>
      <p className="text-[15px] font-medium text-(--k-fg)">{HEAD[system]}</p>
      <p className="col-start-2 mt-0.5 text-[14px] leading-[1.55] text-(--k-muted)">{NOTE[system]}</p>
      <a
        href={REPO}
        className="press group/gh col-start-2 mt-3 -ml-1 inline-flex h-8 w-fit items-center gap-2 rounded-(--radius-control) px-1 text-[14px] text-(--k-fg) pointer-coarse:h-11"
      >
        <GitHubMark className="size-3.5" />
        follow along on GitHub
        {/* It leaves the page, so it nudges the way it points. */}
        <span className="transition-transform duration-150 ease-(--ease-ui) group-hover/gh:translate-x-[1.5px] group-hover/gh:-translate-y-[1.5px]">
          <Arrow dir="up-right" className="size-3.5" />
        </span>
      </a>
    </div>
  );
}
