"use client";

import { lazy, Suspense, useState, useSyncExternalStore } from "react";
import { Arrow, Chevron, GitHubMark } from "@/components/ui/arrow";
import { CopyIcon, useCopy } from "@/components/ui/copy-command";
import { OsMark } from "@/components/ui/os-marks";
import { DOWNLOADS, detectOs, OSES, type Os } from "@/lib/release";
import { REPO } from "@/lib/sections";
import "./download.css";

// The way in: one loud pill that downloads kennel for the visitor's system,
// two small round buttons for the other two, and GitHub.
// The server can't know the system, so it renders "Download Kennel" (to the
// install section) and two empty slots; the browser fills them in on its
// first frame. The pill keeps one width whatever it says and the slots
// their size, so nothing moves when it does. Linux has three formats, so
// there the pill (or the penguin) opens a small menu of them.

const never = () => () => {};

export function useOs() {
  return useSyncExternalStore(never, detectOs, () => null);
}

const PILL =
  "press group/btn inline-flex h-11 items-center gap-2 rounded-full text-[15px] font-medium tracking-[-0.005em] whitespace-nowrap";
const PRIMARY = `${PILL} min-w-[15.5rem] justify-center bg-primary px-5 text-primary-foreground shadow-[inset_0_1px_0_rgb(255_255_255/0.3),0_1px_2px_rgb(0_0_0/0.25),0_10px_30px_-10px_color-mix(in_oklab,var(--foreground)_45%,transparent)] hover:opacity-90 data-[popup-open]:opacity-90`;
const ROUND =
  "press inline-flex size-11 items-center justify-center rounded-full bg-foreground/[0.07] text-ash backdrop-blur-md transition-[background-color,color,opacity] duration-(--dur-hover) hover:bg-foreground/[0.12] hover:text-chalk data-[popup-open]:bg-foreground/[0.12] data-[popup-open]:text-chalk";
const QUIET_PILL = `${PILL} bg-foreground/[0.07] px-4 text-chalk backdrop-blur-md hover:bg-foreground/[0.12]`;

export function DownloadRow({ github = "GitHub" }: { github?: string }) {
  const os = useOs();
  // Before the browser says, two slots for the two "other" systems.
  const others = os ? OSES.filter((o) => o !== os) : [null, null];

  return (
    <div className="flex flex-wrap items-center justify-center gap-2.5">
      <Primary os={os} />
      <div className="flex items-center gap-1.5">
        {others.map((o, i) =>
          o ? (
            <Other key={o} os={o} />
          ) : (
            <span key={i} aria-hidden className={`${ROUND} pointer-events-none opacity-0`} />
          ),
        )}
      </div>
      <GitHubPill label={github} />
    </div>
  );
}

function Primary({ os }: { os: Os | null }) {
  if (!os) {
    return (
      <a href="#install" className={PRIMARY}>
        Download Kennel
        <span className="btn-trail inline-flex">
          <Arrow dir="down" className="size-3.5" />
        </span>
      </a>
    );
  }
  const d = DOWNLOADS[os];
  const inner = (
    <>
      <OsMark os={os} className="size-[17px] -translate-y-px" />
      Download for {d.name}
    </>
  );
  if (d.assets.length > 1) {
    return (
      <Formats os={os} className={PRIMARY}>
        {inner}
        <Chevron className="size-3.5" />
      </Formats>
    );
  }
  return (
    <a href={d.assets[0].href} className={PRIMARY}>
      {inner}
      <span className="btn-trail inline-flex">
        <Arrow dir="down" className="size-3.5" />
      </span>
    </a>
  );
}

function Other({ os }: { os: Os }) {
  const d = DOWNLOADS[os];
  const label = `Download for ${d.name}`;
  const mark = <OsMark os={os} className={os === "linux" ? "size-5" : "size-[15px]"} />;
  if (d.assets.length > 1) {
    return (
      <Formats os={os} className={`${ROUND} dl-fade`} label={label}>
        {mark}
      </Formats>
    );
  }
  return (
    <a href={d.assets[0].href} className={`${ROUND} dl-fade`} aria-label={label} title={label}>
      {mark}
    </a>
  );
}

// A small layer under the button with each format on its own row. The
// menu's code (formats-menu.tsx) loads on its own, after the page: the
// button only appears once the browser has said which system it is, and
// until the menu is in, the same button stands in for it.
const FormatsMenu = lazy(() => import("./formats-menu"));

export function Formats(props: { os: Os; className: string; label?: string; children: React.ReactNode }) {
  return (
    <Suspense
      fallback={
        <button type="button" aria-haspopup="menu" className={props.className} aria-label={props.label} title={props.label}>
          {props.children}
        </button>
      }
    >
      <FormatsMenu {...props} />
    </Suspense>
  );
}

// GitHub. The star count lives in the nav and under the proof figures,
// not here: it arrives after the page does, and a pill that grew then
// would push the download button sideways under the visitor's pointer.
export function GitHubPill({ label = "GitHub" }: { label?: string }) {
  return (
    <a href={REPO} className={QUIET_PILL}>
      <GitHubMark className="size-[17px]" />
      {label}
    </a>
  );
}

const UNQUARANTINE = "xattr -dr com.apple.quarantine /Applications/Kennel.app";

// A command in a small pill you click to copy.
function CopyChip({ text }: { text: string }) {
  const [copied, copy] = useCopy(text);
  return (
    <button
      type="button"
      onClick={copy}
      aria-label={`copy ${text}`}
      className="group inline-flex h-8 max-w-full items-center gap-2 rounded-full bg-foreground/[0.07] pr-1 pl-3 font-mono text-[12px] text-ash transition-colors duration-(--dur-hover) hover:bg-foreground/[0.12] hover:text-chalk"
    >
      <code className="min-w-0 truncate">{text}</code>
      <span className="relative size-6 flex-none">
        <CopyIcon copied={copied} className="size-3" />
      </span>
    </button>
  );
}

// What to know before opening the download: Kennel.app and the Windows
// build aren't signed yet (README.md, "Install"), and the Linux builds
// are x86_64 only. Null until the browser says which system it is.
// `brief` is the hero's: one line under the install line, with the Mac's
// command folded away behind "how to open it", so the first screen keeps
// room for the app and the warning doesn't outweigh the download.
// The release workflow can now notarize the Mac app (docs/RELEASING.md,
// "Signing the Mac build"), but 0.1.0 went out without it: drop MacNote
// and MacBrief's "not signed" copy at the first notarized release.
export function DownloadNote({ className = "", brief = false }: { className?: string; brief?: boolean }) {
  const os = useOs();
  if (os === "macos") return brief ? <MacBrief className={className} /> : <MacNote className={className} />;
  if (os === "windows") {
    return (
      <p className={`dl-fade ${className}`}>
        Not signed yet, so Windows may warn you the first time Kennel opens.
      </p>
    );
  }
  if (os === "linux") {
    return <p className={`dl-fade ${className}`}>For x86_64, with glibc 2.35 or newer and a Vulkan driver.</p>;
  }
  return null;
}

function MacNote({ className }: { className: string }) {
  return (
    <div className={`dl-fade flex w-full min-w-0 flex-col items-center gap-2 px-4 ${className}`}>
      <p className="max-w-full">Not signed yet: after moving Kennel.app to Applications, run this once.</p>
      <CopyChip text={UNQUARANTINE} />
    </div>
  );
}

function MacBrief({ className }: { className: string }) {
  const [open, setOpen] = useState(false);
  return (
    <div className={`dl-fade flex w-full min-w-0 flex-col items-center gap-2 px-4 ${className}`}>
      <p className="max-w-full">
        Or paste that in a terminal. The download isn&rsquo;t signed yet:{" "}
        <button
          type="button"
          aria-expanded={open}
          aria-controls="dl-unquarantine"
          onClick={() => setOpen((o) => !o)}
          className="underline decoration-current/35 underline-offset-[3px] transition-colors duration-(--dur-hover) hover:text-chalk hover:decoration-current"
        >
          how to open it
        </button>
      </p>
      <div id="dl-unquarantine" hidden={!open} className="dl-fade max-w-full">
        <p className="mb-2">After moving Kennel.app to Applications, run this once.</p>
        <CopyChip text={UNQUARANTINE} />
      </div>
    </div>
  );
}

export function StarIcon({ className = "size-3.5" }: { className?: string }) {
  return (
    <svg viewBox="0 0 16 16" fill="currentColor" className={`flex-none ${className}`} aria-hidden>
      <path d="M8 1.25l2.03 4.11 4.54.66-3.29 3.2.78 4.52L8 11.6l-4.06 2.14.78-4.52-3.29-3.2 4.54-.66L8 1.25Z" />
    </svg>
  );
}
