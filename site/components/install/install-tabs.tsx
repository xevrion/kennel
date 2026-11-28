"use client";

import { motion } from "motion/react";
import { useRef, useState, useSyncExternalStore } from "react";
import { CopyIcon, useCopy } from "@/components/ui/copy-command";
import { Dashes, LitMark } from "@/components/ui/frame";
import { StatusMark } from "@/components/ui/marks";
import { INSTALL, INSTALL_WINDOWS, REPO } from "@/lib/sections";

// The install rows under the doghouse, in the page's own language: dashed
// cells edge to edge, no box. A row of systems (lit where it is ready, an
// asleep ring where it is in testing), the system's command on its own line
// with a tonal copy pill, and what the installer promises as three cells.
// Every panel stacks in one grid cell, so switching never changes the
// height. Arrow keys move between the systems (WAI-ARIA tabs, automatic
// activation).

const SYSTEMS = [
  { id: "linux", state: "ready", ready: true },
  { id: "macos", state: "ready", ready: true },
  { id: "windows", state: "ready", ready: true },
] as const;
type System = (typeof SYSTEMS)[number]["id"];

// The line each system pastes, the prompt it shows before it, what its
// installer promises, and the package managers that install the same build
// (each tried against the release by .github/workflows/install-test.yml).
type Also = { via: string; command: string };
const COMMANDS: Record<System, { command: string; prompt: string; promises: string[]; also: Also[] }> = {
  linux: {
    command: INSTALL,
    prompt: "$",
    promises: ["Checked against its SHA-256", "Installs for your user, no sudo"],
    also: [
      { via: "Homebrew", command: "brew install xevrion/tap/kennel" },
      { via: "NixOS", command: "nix run github:xevrion/kennel" },
    ],
  },
  macos: {
    command: INSTALL,
    prompt: "$",
    promises: ["Checked against its SHA-256", "kennel.app in your Applications, no sudo"],
    also: [{ via: "Homebrew", command: "brew install --cask xevrion/tap/kennel" }],
  },
  windows: {
    command: INSTALL_WINDOWS,
    prompt: ">",
    promises: ["Checked against its SHA-256", "Installs for your user, no admin"],
    also: [
      { via: "winget", command: "winget install --id xevrion.kennel -s winget" },
      {
        via: "Scoop",
        command: "scoop bucket add xevrion https://github.com/xevrion/scoop-bucket; scoop install xevrion/kennel",
      },
    ],
  },
};

const PAD = "px-6 sm:px-10";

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

  const select = (i: number) => {
    const n = (i + SYSTEMS.length) % SYSTEMS.length;
    setPicked(SYSTEMS[n].id);
    tabs.current[n]?.focus();
  };

  const onKey = (e: React.KeyboardEvent) => {
    const keys: Record<string, number> = {
      ArrowRight: index + 1,
      ArrowLeft: index - 1,
      Home: 0,
      End: SYSTEMS.length - 1,
    };
    if (e.key in keys) {
      e.preventDefault();
      select(keys[e.key]);
    }
  };

  return (
    <div className="relative">
      {/* The systems, one dashed cell each. */}
      <div role="tablist" aria-label="your system" className="relative grid grid-cols-3" onKeyDown={onKey}>
        <Dashes className="absolute inset-x-0 top-0" />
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
              className={`focus-inset relative flex h-14 items-center gap-2.5 px-4 text-left transition-colors duration-(--dur-hover) sm:px-10 ${
                on ? "text-chalk" : "text-smoke hover:text-ash"
              }`}
            >
              {i > 0 && <Dashes vertical className="absolute inset-y-0 left-0" />}
              {on && (
                <motion.span
                  layoutId="install-tab"
                  aria-hidden
                  className="absolute inset-px bg-foreground/[0.045]"
                  transition={{
                    type: "spring",
                    bounce: 0,
                    duration: 0.35,
                  }}
                />
              )}
              {/* One box for both marks, so the names after them line up. */}
              <span className="relative flex w-2.5 flex-none justify-center">
                {s.ready ? <LitMark lit={on} size={8} /> : <StatusMark status="asleep" label={false} tone="page" />}
              </span>
              <span className="relative t-label">
                {s.id}
                <span className="max-sm:hidden">
                  <span className="text-smoke"> · </span>
                  {s.state}
                </span>
              </span>
            </button>
          );
        })}
      </div>

      {/* The panels share one cell: the tallest sets the height. */}
      <div className="grid">
        {SYSTEMS.map((s) => {
          const on = s.id === system;
          return (
            <div
              key={s.id}
              role="tabpanel"
              id={`install-panel-${s.id}`}
              aria-labelledby={`install-tab-${s.id}`}
              inert={!on}
              className={`[grid-area:1/1] transition-opacity duration-200 ${on ? "" : "invisible opacity-0"}`}
            >
              <Command system={s.id} />
            </div>
          );
        })}
      </div>
    </div>
  );
}

// The command, what it promises, and the package managers after it.
function Command({ system }: { system: System }) {
  const { command, prompt, promises, also } = COMMANDS[system];
  return (
    <>
      <div className={`relative flex min-h-[84px] items-center gap-4 py-4 ${PAD}`}>
        <Dashes className="absolute inset-x-0 top-0" />
        {/* The command breaks anywhere on a narrow phone rather than push
            the page sideways; a long URL has no other place to break. */}
        <code className="min-w-0 flex-1 font-term text-[13px] leading-[1.6] text-chalk [overflow-wrap:anywhere] max-[399px]:text-[12px] sm:text-[15.5px] sm:[overflow-wrap:normal]">
          <span aria-hidden className="mr-3 text-smoke select-none">
            {prompt}
          </span>
          {command}
        </code>
        <CopyPill text={command} label="copy the install command" />
      </div>

      <ul className="relative grid sm:grid-cols-3">
        <Dashes className="absolute inset-x-0 top-0" />
        {promises.map((line, i) => (
          <Pledge key={line} first={i === 0}>
            {line}
          </Pledge>
        ))}
        <Pledge>
          <span>
            Packages on the{" "}
            <a
              className="rounded-(--radius-key) text-chalk underline decoration-rule-hi underline-offset-4 transition-colors duration-(--dur-hover) hover:decoration-ash pointer-coarse:py-[13px]"
              href={`${REPO}/releases/latest`}
            >
              releases page
            </a>
          </span>
        </Pledge>
      </ul>

      {/* The same build through a package manager, one row each, quieter
          than the line above. */}
      <ul className="relative">
        {also.map(({ via, command: line }) => (
          <li key={via} className={`relative flex min-h-[60px] items-center gap-4 py-3 ${PAD}`}>
            <Dashes className="absolute inset-x-0 top-0" />
            <span className="w-20 flex-none t-label text-smoke sm:w-24">{via}</span>
            <code className="min-w-0 flex-1 font-term text-[12.5px] leading-[1.6] text-ash [overflow-wrap:anywhere] sm:text-[13.5px]">
              {line}
            </code>
            <CopyPill text={line} label={`copy the ${via} command`} small />
          </li>
        ))}
      </ul>
    </>
  );
}

// A tonal copy pill: the icon and "Copy", crossfading to "Copied". The small
// one, for the package manager rows, is the icon alone.
function CopyPill({ text, label, small = false }: { text: string; label: string; small?: boolean }) {
  const [copied, copy] = useCopy(text);
  return (
    <>
      <button
        type="button"
        onClick={copy}
        aria-label={copied ? "copied" : label}
        className={`press flex h-9 flex-none items-center gap-2 rounded-full text-[13px] font-medium transition-colors duration-200 pointer-coarse:h-11 pointer-coarse:min-w-11 ${
          small ? "w-9 justify-center" : "pr-3.5 pl-3"
        } ${copied ? "bg-primary text-primary-foreground" : "bg-foreground/[0.07] text-chalk hover:bg-foreground/[0.12]"}`}
      >
        <span className="relative size-4">
          <CopyIcon copied={copied} className="size-3.5" check="text-primary-foreground" />
        </span>
        {/* Both words in one cell, so the pill keeps its width. */}
        {!small && (
          <span className="grid max-sm:hidden">
            <span className={`[grid-area:1/1] transition-opacity duration-150 ${copied ? "opacity-0" : ""}`}>Copy</span>
            <span className={`[grid-area:1/1] transition-opacity duration-150 ${copied ? "" : "opacity-0"}`}>Copied</span>
          </span>
        )}
      </button>
      <span className="sr-only" aria-live="polite">
        {copied ? "copied to the clipboard" : ""}
      </span>
    </>
  );
}

function Pledge({ first = false, children }: { first?: boolean; children: React.ReactNode }) {
  return (
    <li className="relative flex items-center gap-2.5 px-6 py-4 text-[13.5px] text-ash sm:py-5 sm:pr-4 sm:pl-10">
      {!first && <Dashes className="absolute inset-x-0 top-0 sm:hidden" />}
      {!first && <Dashes vertical className="absolute inset-y-0 left-0 max-sm:hidden" />}
      <svg
        viewBox="0 0 12 12"
        className="size-3 flex-none text-chalk"
        fill="none"
        stroke="currentColor"
        strokeWidth={1.6}
        aria-hidden
      >
        <path d="M2.5 6.2 5 8.5l4.5-5" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
      {children}
    </li>
  );
}
