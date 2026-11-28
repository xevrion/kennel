"use client";

import { Menu } from "@base-ui/react/menu";
import { useSyncExternalStore } from "react";
import { Arrow, Chevron, GitHubMark } from "@/components/ui/arrow";
import { OsMark } from "@/components/ui/os-marks";
import { DOWNLOADS, detectOs, OSES, type Os } from "@/lib/release";
import { REPO } from "@/lib/sections";
import { formatStars, useStars } from "@/lib/stars";
import "./download.css";

// The way in: one loud pill that downloads kennel for the visitor's system,
// two small round buttons for the other two, and GitHub with its stars.
// The server can't know the system, so it renders "Download kennel" (to the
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
        Download kennel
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

// A small layer under the button with each format on its own row.
function Formats({ os, className, label, children }: { os: Os; className: string; label?: string; children: React.ReactNode }) {
  const d = DOWNLOADS[os];
  return (
    <Menu.Root modal={false}>
      <Menu.Trigger className={className} aria-label={label} title={label}>
        {children}
      </Menu.Trigger>
      <Menu.Portal>
        <Menu.Positioner sideOffset={8} align="center" className="z-50 outline-none">
          <Menu.Popup className="dl-menu min-w-[15.5rem] origin-(--transform-origin) rounded-2xl bg-popover p-1.5 text-left shadow-[0_0_0_1px_var(--rule-hi),0_16px_40px_-12px_rgb(0_0_0/0.5)] outline-none">
            <p className="px-3 pt-1.5 pb-1 font-mono text-[11.5px] text-smoke">
              kennel for {d.name}
            </p>
            {d.assets.map((a) => (
              <Menu.LinkItem
                key={a.href}
                href={a.href}
                closeOnClick
                className="flex h-11 items-center justify-between gap-6 rounded-[10px] px-3 text-[14px] text-chalk outline-none data-[highlighted]:bg-foreground/[0.07]"
              >
                <span className="font-mono text-[13px]">{a.label}</span>
                <span className="text-[13px] text-smoke">{a.note}</span>
              </Menu.LinkItem>
            ))}
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}

// GitHub, with the star count once GitHub says it. Until then (and if it
// never does) the pill is just "GitHub".
export function GitHubPill({ label = "GitHub" }: { label?: string }) {
  const stars = useStars();
  return (
    <a href={REPO} className={QUIET_PILL}>
      <GitHubMark className="size-[17px]" />
      {label}
      {stars ? (
        <span className="dl-fade -mr-1 ml-0.5 inline-flex h-6 items-center gap-1 rounded-full bg-foreground/[0.07] px-2 font-mono text-[12.5px] text-ash tabular-nums">
          <StarIcon className="size-3" />
          {formatStars(stars)}
        </span>
      ) : null}
    </a>
  );
}

export function StarIcon({ className = "size-3.5" }: { className?: string }) {
  return (
    <svg viewBox="0 0 16 16" fill="currentColor" className={`flex-none ${className}`} aria-hidden>
      <path d="M8 1.25l2.03 4.11 4.54.66-3.29 3.2.78 4.52L8 11.6l-4.06 2.14.78-4.52-3.29-3.2 4.54-.66L8 1.25Z" />
    </svg>
  );
}
