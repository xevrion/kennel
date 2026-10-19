"use client";

import { useRef } from "react";
import { useHotkey } from "@/lib/use-hotkey";
import { Keys } from "./keys";

// Buttons. Three kinds, two sizes (DESIGN.md, "Buttons"):
//   porch  the one thing to do here: get kennel, and each demo's one
//          button. A porchlight key with a darker lip that presses down
//          1px into it (the lip thins) as well as scaling.
//   pane   everything else that is a button: graphite with a hairline ring.
//   quiet  text only, for links that sit in a row of buttons.
// A button may carry a key: `hotkey="d"` shows the keycap inside and makes
// that key press it.

type Kind = "porch" | "pane" | "quiet";
type Size = "md" | "lg";

const BASE =
  "press group/btn relative inline-flex select-none items-center justify-center gap-2 whitespace-nowrap rounded-(--radius-control) font-sans font-medium tracking-[-0.005em] disabled:pointer-events-none disabled:opacity-50";

const KIND: Record<Kind, string> = {
  porch:
    "on-porch bg-porch text-night shadow-[inset_0_-2px_0_var(--ember),inset_0_1px_0_rgb(255_255_255/0.35),0_1px_2px_rgb(0_0_0/0.4)] hover:bg-porch-hi active:translate-y-px active:shadow-[inset_0_-1px_0_var(--ember),inset_0_1px_0_rgb(255_255_255/0.3)] motion-reduce:active:translate-y-0",
  pane: "bg-pane text-chalk shadow-[0_0_0_1px_var(--rule-hi),inset_0_1px_0_rgb(255_255_255/0.05),0_1px_2px_rgb(0_0_0/0.4)] hover:bg-pane-hi",
  quiet: "text-ash hover:text-chalk",
};

// A finger gets 44px whatever the size; a mouse keeps the compact 36.
const SIZE: Record<Size, string> = {
  md: "h-9 px-3.5 text-[14px] pointer-coarse:h-11",
  lg: "h-11 px-[18px] text-[15px]",
};
const QUIET = "h-9 px-1 text-[14px] pointer-coarse:h-11";

// `d` (or any key a link answers to) lands at once: a key never waits on
// the page's smooth scroll, which stays for clicks.
function follow(a: HTMLAnchorElement | null) {
  const href = a?.getAttribute("href");
  if (href?.startsWith("#") && href.length > 1) {
    document.getElementById(href.slice(1))?.scrollIntoView({ behavior: "instant" });
    history.replaceState(null, "", href);
  } else a?.click();
}

type Common = {
  kind?: Kind;
  size?: Size;
  hotkey?: string;
  icon?: React.ReactNode;
  /** An icon after the label (an Arrow, usually). */
  trail?: React.ReactNode;
  className?: string;
  children: React.ReactNode;
};

function Inner({ icon, trail, hotkey, kind, children }: Pick<Common, "icon" | "trail" | "hotkey" | "kind" | "children">) {
  return (
    <>
      {icon}
      <span>{children}</span>
      {/* The trail nudges 2px the way it points (.btn-trail, globals.css). */}
      {trail && <span className="btn-trail -mr-0.5 inline-flex">{trail}</span>}
      {/* No keycap under a finger: there is no key to press (a phone held
          sideways is wide enough to pass the sm test). */}
      {hotkey && (
        <span className="-mr-1 ml-0.5 hidden sm:inline-flex pointer-coarse:hidden" aria-hidden>
          <Keys keys={hotkey} tone={kind === "porch" ? "porch" : "pane"} />
        </span>
      )}
    </>
  );
}

export function ButtonLink({
  href,
  kind = "pane",
  size = "md",
  hotkey,
  icon,
  trail,
  className = "",
  children,
  ...rest
}: Common & Omit<React.AnchorHTMLAttributes<HTMLAnchorElement>, "children">) {
  const ref = useRef<HTMLAnchorElement>(null);
  useHotkey(hotkey, () => follow(ref.current));
  return (
    <a
      ref={ref}
      href={href}
      className={`${BASE} ${KIND[kind]} ${kind === "quiet" ? QUIET : SIZE[size]} ${className}`}
      aria-keyshortcuts={hotkey}
      {...rest}
    >
      <Inner icon={icon} trail={trail} hotkey={hotkey} kind={kind}>
        {children}
      </Inner>
    </a>
  );
}

export function Button({
  kind = "pane",
  size = "md",
  hotkey,
  icon,
  trail,
  className = "",
  children,
  type = "button",
  ...rest
}: Common & Omit<React.ButtonHTMLAttributes<HTMLButtonElement>, "children">) {
  const ref = useRef<HTMLButtonElement>(null);
  useHotkey(hotkey, () => ref.current?.click());
  return (
    <button
      ref={ref}
      type={type}
      className={`${BASE} ${KIND[kind]} ${kind === "quiet" ? QUIET : SIZE[size]} ${className}`}
      aria-keyshortcuts={hotkey}
      {...rest}
    >
      <Inner icon={icon} trail={trail} hotkey={hotkey} kind={kind}>
        {children}
      </Inner>
    </button>
  );
}
