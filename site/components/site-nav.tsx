"use client";

import { AnimatePresence, LayoutGroup, motion, useReducedMotion } from "motion/react";
import { useCallback, useEffect, useRef, useState } from "react";
import { Formats, useOs } from "@/components/download/download";
import { ThemeToggle } from "@/components/theme";
import { setActiveSection, useActiveSection } from "@/lib/active-section";
import { DOWNLOADS } from "@/lib/release";
import { REPO, SECTIONS } from "@/lib/sections";
import { formatStars, useStars } from "@/lib/stars";
import "./download/download.css";
import { GitHubMark } from "./ui/arrow";
import { OsMark } from "./ui/os-marks";
import { Wordmark } from "./ui/wordmark";

// The nav. At the top of the page it is a bar with no background, lined
// up with the page's column: the logo, the sections, GitHub, light or
// dark, and Download. A little way down it gathers into a floating pill of
// frosted glass, centred and narrower, on one spring, and spreads back out
// at the top. Only the nav's own box changes size; it sits in a 56px slot
// that never does, so nothing on the page moves. A soft lamplight pill sits
// behind the section you're reading and slides between links (and to the
// one under the pointer). On a phone the pill holds the logo, Download and
// a menu button that drops a sheet with the sections.

const LINKS = [SECTIONS.sessions, SECTIONS.restart, SECTIONS.sleep, SECTIONS.install];

const SPRING = { type: "spring", bounce: 0.18, duration: 0.55 } as const;
const SLIDE = { type: "spring", bounce: 0.15, duration: 0.4 } as const;
const FADE = { duration: 0.2, ease: [0.23, 1, 0.32, 1] } as const;
const INSTANT = { duration: 0 } as const;

// How far down the page the bar becomes the pill.
const GATHER_AT = 24;
// The page's column (components/ui/frame.tsx, Wrap) and the pill's width.
const COLUMN = 1232;
const PILL = 860;

// Every control in the nav is 32px tall. On a touch screen each one keeps
// its 32px look but takes taps over 44px.
const CONTROL =
  "press relative inline-flex h-8 items-center rounded-full focus-visible:outline-offset-1 pointer-coarse:before:absolute pointer-coarse:before:-inset-1.5";
const QUIET = `${CONTROL} text-ash transition-colors duration-(--dur-hover) hover:bg-foreground/[0.07] hover:text-chalk`;

function useViewportWidth() {
  // The column's width until the browser says; at the top the bar is the
  // column, so a guess that's too wide changes nothing it draws.
  const [vw, setVw] = useState(COLUMN);
  useEffect(() => {
    const on = () => setVw(document.documentElement.clientWidth);
    on();
    window.addEventListener("resize", on);
    return () => window.removeEventListener("resize", on);
  }, []);
  return vw;
}

export function SiteNav() {
  const active = useActiveSection();
  const [scrolled, setScrolled] = useState(false);
  const [open, setOpen] = useState(false);
  const vw = useViewportWidth();
  const reduce = !!useReducedMotion();

  useEffect(() => {
    const on = () => {
      setScrolled(window.scrollY > GATHER_AT);
      // Back at the top, no section is "where you are".
      if (window.scrollY < window.innerHeight * 0.4) setActiveSection("");
    };
    on();
    window.addEventListener("scroll", on, { passive: true });
    return () => window.removeEventListener("scroll", on);
  }, []);

  // The sheet is the phone's; a window that grows past it closes it.
  useEffect(() => {
    const mq = window.matchMedia("(min-width: 768px)");
    const on = () => mq.matches && setOpen(false);
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  }, []);

  // An open sheet hangs from the pill, so it gathers even at the top.
  const pill = scrolled || open;
  // At the top the logo's mark and the button's edge sit on the column's
  // edges (the logo link has 8px of its own); in the pill, 8px in, so the
  // button's ends are concentric with the pill's.
  const gutter = vw < 640 ? 20 : 32;
  const shape = pill
    ? { maxWidth: Math.min(PILL, vw - 24), height: 48, y: 12, paddingLeft: 8, paddingRight: 8 }
    : { maxWidth: Math.min(COLUMN, vw), height: 56, y: 0, paddingLeft: gutter - 8, paddingRight: gutter };

  return (
    <header className="pointer-events-none sticky top-0 z-40 flex h-14 justify-center">
      <motion.div
        initial={false}
        animate={shape}
        transition={reduce ? INSTANT : SPRING}
        data-pill={pill || undefined}
        className="pointer-events-auto relative flex h-14 w-full items-center gap-2"
      >
        <Glass shown={pill} reduce={reduce} />

        <a
          href="#top"
          onClick={() => setOpen(false)}
          className="press relative flex h-8 flex-none items-center rounded-full px-2"
          aria-label="Kennel, back to top"
        >
          <Wordmark size={22} />
        </a>

        <Sections active={active} reduce={reduce} />

        <div className="ml-auto flex flex-none items-center gap-1.5">
          <GitHubChip className="max-md:hidden" />
          <ThemeToggle className="relative size-8 focus-visible:outline-offset-1 max-md:hidden pointer-coarse:size-8 pointer-coarse:before:absolute pointer-coarse:before:-inset-1.5" />
          <Download />
          <Menu open={open} setOpen={setOpen} active={active} reduce={reduce} />
        </div>
      </motion.div>
    </header>
  );
}

// The pill's glass: drawn under everything, faded in as the bar gathers.
// Over the moving hero a phone gets a denser surface with no blur.
function Glass({ shown, reduce }: { shown: boolean; reduce: boolean }) {
  return (
    <motion.span
      aria-hidden
      initial={false}
      animate={{ opacity: shown ? 1 : 0 }}
      transition={reduce ? INSTANT : FADE}
      className="pointer-events-none absolute inset-0 rounded-full bg-background/80 shadow-[inset_0_0_0_1px_var(--rule-hi),0_1px_2px_rgb(0_0_0/0.05),0_12px_32px_-12px_rgb(0_0_0/0.18)] backdrop-blur-2xl backdrop-saturate-150 pointer-coarse:bg-background/92 pointer-coarse:backdrop-blur-none dark:bg-popover/80 dark:shadow-[inset_0_0_0_1px_var(--rule-hi),inset_0_1px_0_rgb(255_255_255/0.05),0_2px_6px_-2px_rgb(0_0_0/0.5),0_16px_40px_-12px_rgb(0_0_0/0.7)] pointer-coarse:dark:bg-popover/92"
    />
  );
}

// The section links, with one lamplight pill behind the section in view,
// or the link under the pointer while there is one. In the hero, none.
function Sections({ active, reduce }: { active: string; reduce: boolean }) {
  const [hover, setHover] = useState<string | null>(null);
  const target = hover ?? (LINKS.some((s) => s.id === active) ? active : null);
  // Where the pill was last, so it fades out there instead of vanishing.
  const [last, setLast] = useState<string | null>(null);
  if (target && target !== last) setLast(target);
  const at = target ?? last;

  return (
    <nav aria-label="sections" className="flex flex-1 justify-center max-md:hidden" onPointerLeave={() => setHover(null)}>
      <LayoutGroup id="nav-sections">
        <ul className="flex items-center gap-0.5">
          {LINKS.map((s) => {
            const on = active === s.id;
            return (
              <li key={s.id} className="flex">
                <a
                  href={`#${s.id}`}
                  aria-current={on ? "location" : undefined}
                  onPointerEnter={(e) => e.pointerType === "mouse" && setHover(s.id)}
                  className={`${CONTROL} px-3 text-[13.5px] whitespace-nowrap capitalize transition-colors duration-(--dur-hover) hover:text-chalk ${
                    on ? "text-chalk" : "text-ash"
                  }`}
                >
                  {at === s.id && (
                    <motion.span
                      layoutId="nav-lamp"
                      aria-hidden
                      initial={{ opacity: 0 }}
                      animate={{ opacity: target ? 1 : 0 }}
                      transition={reduce ? INSTANT : { layout: SLIDE, opacity: FADE }}
                      className="absolute inset-0 rounded-full bg-lamp/[0.08] dark:bg-lamp/[0.1]"
                    />
                  )}
                  <span className="relative">{s.name}</span>
                </a>
              </li>
            );
          })}
        </ul>
      </LayoutGroup>
    </nav>
  );
}

// GitHub, and its stars once GitHub says how many. Nothing extra before
// that, or if it never does (rate limited, the repo still private): the
// chip is then just the mark, the same size as the theme button.
function GitHubChip({ className = "" }: { className?: string }) {
  const stars = useStars();
  return (
    <a
      href={REPO}
      aria-label={stars ? `Kennel on GitHub, ${stars} stars` : "Kennel on GitHub"}
      className={`${QUIET} min-w-8 justify-center gap-1.5 ${stars ? "pr-2.5 pl-2" : ""} ${className}`}
    >
      <GitHubMark className="size-4" />
      {stars ? <span className="dl-fade font-mono text-[12px] leading-none tabular-nums">{formatStars(stars)}</span> : null}
    </a>
  );
}

// The one bright button. For the visitor's system once the browser says
// which ("Download for macOS" where there's room, "Download" where there
// isn't); Linux opens the menu of its three formats. Before that, and on a
// phone, which can't run kennel, it goes to the install section.
function Download() {
  const os = useOs();
  const className = `${CONTROL} flex-none gap-1.5 bg-primary px-3.5 text-[13px] font-medium whitespace-nowrap text-primary-foreground shadow-[inset_0_1px_0_rgb(255_255_255/0.25),0_1px_2px_rgb(0_0_0/0.2)] transition-opacity duration-(--dur-hover) hover:opacity-85 data-[popup-open]:opacity-85`;
  if (!os) {
    return (
      <a href="#install" className={className}>
        Download
      </a>
    );
  }
  const d = DOWNLOADS[os];
  const inner = (
    <>
      <OsMark os={os} className={os === "linux" ? "size-4" : "size-3.5 -translate-y-px"} />
      <span>
        Download<span className="max-lg:hidden"> for {d.name}</span>
      </span>
    </>
  );
  if (d.assets.length > 1) {
    return (
      <Formats os={os} className={className}>
        {inner}
      </Formats>
    );
  }
  return (
    <a href={d.assets[0].href} className={className}>
      {inner}
    </a>
  );
}

// The phone's menu: a button in the pill and a sheet under it with the
// sections, GitHub and the theme. It closes on a link, a tap outside, esc,
// or the button, and keeps Tab inside itself while open.
function Menu({
  open,
  setOpen,
  active,
  reduce,
}: {
  open: boolean;
  setOpen: (o: boolean) => void;
  active: string;
  reduce: boolean;
}) {
  const button = useRef<HTMLButtonElement>(null);
  const sheet = useRef<HTMLDivElement>(null);

  const close = useCallback(
    (refocus: boolean) => {
      setOpen(false);
      if (refocus) button.current?.focus();
    },
    [setOpen],
  );

  useEffect(() => {
    if (!open) return;
    sheet.current?.querySelector<HTMLElement>("a,button")?.focus({ preventScroll: true });
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        close(true);
        return;
      }
      if (e.key !== "Tab" || !sheet.current || !button.current) return;
      const stops = [button.current, ...sheet.current.querySelectorAll<HTMLElement>("a,button")];
      const i = stops.indexOf(document.activeElement as HTMLElement);
      const next = e.shiftKey ? (i <= 0 ? stops.length - 1 : i - 1) : i === stops.length - 1 ? 0 : i + 1;
      e.preventDefault();
      stops[next].focus();
    };
    const onDown = (e: PointerEvent) => {
      const t = e.target as Node;
      if (!sheet.current?.contains(t) && !button.current?.contains(t)) close(false);
    };
    document.addEventListener("keydown", onKey);
    document.addEventListener("pointerdown", onDown);
    return () => {
      document.removeEventListener("keydown", onKey);
      document.removeEventListener("pointerdown", onDown);
    };
  }, [open, close]);

  return (
    <>
      <button
        ref={button}
        type="button"
        aria-expanded={open}
        aria-controls="nav-sheet"
        aria-label={open ? "close menu" : "menu"}
        onClick={() => setOpen(!open)}
        className={`${QUIET} w-8 justify-center md:hidden ${open ? "bg-foreground/[0.07] text-chalk" : ""}`}
      >
        <MenuIcon open={open} />
      </button>
      <AnimatePresence>
        {open && (
          <motion.div
            ref={sheet}
            id="nav-sheet"
            initial={reduce ? false : { opacity: 0, y: -6, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={reduce ? { opacity: 0, transition: INSTANT } : { opacity: 0, y: -4, scale: 0.98, transition: { duration: 0.12 } }}
            transition={reduce ? INSTANT : { type: "spring", bounce: 0.15, duration: 0.35 }}
            className="absolute inset-x-0 top-full mt-2 origin-top rounded-[24px] bg-background/95 p-2 shadow-[inset_0_0_0_1px_var(--rule-hi),0_16px_40px_-12px_rgb(0_0_0/0.25)] backdrop-blur-xl md:hidden dark:bg-popover/95 dark:shadow-[inset_0_0_0_1px_var(--rule-hi),inset_0_1px_0_rgb(255_255_255/0.05),0_20px_48px_-12px_rgb(0_0_0/0.8)]"
          >
            <nav aria-label="sections">
              <ul className="flex flex-col">
                {LINKS.map((s) => {
                  const on = active === s.id;
                  return (
                    <li key={s.id}>
                      <a
                        href={`#${s.id}`}
                        aria-current={on ? "location" : undefined}
                        onClick={() => close(false)}
                        className={`focus-inset flex h-11 items-center rounded-2xl px-4 text-[15px] capitalize transition-colors duration-(--dur-hover) ${
                          on ? "bg-lamp/[0.1] text-chalk" : "text-ash active:bg-foreground/[0.07]"
                        }`}
                      >
                        {s.name}
                      </a>
                    </li>
                  );
                })}
              </ul>
            </nav>
            <div className="mx-2 mt-2 flex items-center justify-between border-t border-rule pt-2">
              <GitHubChip className="focus-inset" />
              <ThemeToggle className="focus-inset relative size-8 pointer-coarse:size-8" />
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </>
  );
}

// Two lines that turn into a cross. 16px, 1.5 stroke, like the other icons.
function MenuIcon({ open }: { open: boolean }) {
  const line = "transition-transform duration-200 ease-(--ease-ui) motion-reduce:transition-none";
  const box = { transformBox: "fill-box", transformOrigin: "center" } as const;
  return (
    <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth={1.5} strokeLinecap="round" className="size-4" aria-hidden>
      <path d="M3 5.5h10" className={line} style={{ ...box, transform: open ? "translateY(2.5px) rotate(45deg)" : "none" }} />
      <path d="M3 10.5h10" className={line} style={{ ...box, transform: open ? "translateY(-2.5px) rotate(-45deg)" : "none" }} />
    </svg>
  );
}
