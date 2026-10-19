"use client";

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { setActiveSection, useActiveSection } from "@/lib/active-section";
import { REPO, SECTIONS } from "@/lib/sections";
import { GitHubMark } from "./ui/arrow";
import { ButtonLink } from "./ui/button";
import { Wordmark } from "./ui/wordmark";

// The nav is one pane floating over the wall: a graphite pill with the
// pane's lit top edge, holding the name, where you are as a path
// (~/sessions), the sections and the way in. Over the hero it is mostly
// glass; once the page moves under it, it thickens and casts a shadow.
// The section you are in carries a small lit pane that slides between the
// links, so the nav reads as one object instead of a row of words.

const LINKS = [SECTIONS.sessions, SECTIONS.restart, SECTIONS.sleep, SECTIONS.install];
const NAMES: Record<string, string> = Object.fromEntries(Object.values(SECTIONS).map((s) => [s.id, s.name]));
const LONGEST = Object.values(NAMES).reduce((a, b) => (b.length > a.length ? b : a), "");

type Mark = { x: number; w: number };

export function SiteNav() {
  const active = useActiveSection();
  const [scrolled, setScrolled] = useState(false);

  useEffect(() => {
    const on = () => {
      setScrolled(window.scrollY > 8);
      // Back at the top, no section is "where you are".
      if (window.scrollY < window.innerHeight * 0.4) setActiveSection("");
    };
    on();
    window.addEventListener("scroll", on, { passive: true });
    return () => window.removeEventListener("scroll", on);
  }, []);

  const path = active && NAMES[active] ? NAMES[active] : "";
  // Keep the last name while the path folds away, so it closes as words
  // instead of blinking empty first.
  const [lastPath, setLastPath] = useState(path);
  if (path && path !== lastPath) setLastPath(path);
  const shownPath = path || lastPath;

  // Where the lit pane sits: measured from the links themselves, so it fits
  // each word exactly and follows a font that loads late.
  const navRef = useRef<HTMLElement>(null);
  const linkRefs = useRef<Record<string, HTMLAnchorElement | null>>({});
  const [marks, setMarks] = useState<Record<string, Mark>>({});
  useLayoutEffect(() => {
    const nav = navRef.current;
    if (!nav) return;
    const measure = () => {
      const next: Record<string, Mark> = {};
      for (const s of LINKS) {
        const a = linkRefs.current[s.id];
        if (a) next[s.id] = { x: a.offsetLeft, w: a.offsetWidth };
      }
      setMarks(next);
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(nav);
    document.fonts?.ready.then(measure);
    return () => ro.disconnect();
  }, []);
  const onLink = LINKS.some((s) => s.id === active);
  // The pane stays on the last link while it fades out, when the section
  // you are in has no link of its own.
  const [lastLink, setLastLink] = useState("");
  if (onLink && active !== lastLink) setLastLink(active);
  const mark = marks[onLink ? active : lastLink];

  return (
    <header className="pointer-events-none sticky top-0 z-40 flex h-16 items-start justify-center px-3 pt-2.5">
      <div
        className={`pointer-events-auto flex h-12 w-full max-w-[1000px] items-center gap-1 rounded-full pr-1.5 pl-2 backdrop-blur-xl backdrop-saturate-150 transition-[background-color,box-shadow] duration-(--dur-reveal) ease-(--ease-wake) lg:w-auto ${
          scrolled
            ? "bg-graphite/80 shadow-[0_0_0_1px_var(--rule-hi),inset_0_1px_0_rgb(255_255_255/0.06),0_18px_40px_-18px_rgb(0_0_0/0.85),0_6px_14px_-8px_rgb(0_0_0/0.6)]"
            : "bg-graphite/45 shadow-[0_0_0_1px_var(--rule),inset_0_1px_0_rgb(255_255_255/0.04)]"
        }`}
      >
        <a
          href="#top"
          className="press flex h-9 items-center rounded-full pr-1.5 pl-1.5 pointer-coarse:h-11"
          aria-label="kennel, back to top"
        >
          <Wordmark size={22} />
        </a>

        {/* The path opens beside the name once there is somewhere to be,
            growing from nothing rather than popping in: a bare "~/" at the
            top would read as a placeholder. */}
        <div
          className="hidden min-w-0 transition-[grid-template-columns,opacity] duration-(--dur-reveal) ease-(--ease-wake) min-[375px]:grid"
          style={{ gridTemplateColumns: path ? "1fr" : "0fr", opacity: path ? 1 : 0 }}
          aria-hidden={!path}
        >
          <p className="t-label flex min-w-0 items-center overflow-hidden pr-2 whitespace-nowrap text-smoke">
            <span>~/</span>
            {/* The name sits over an invisible copy of the longest one, so
                the slot keeps one width and the pill doesn't grow and shrink
                as you scroll from section to section. */}
            <span className="grid">
              <span aria-hidden className="invisible col-start-1 row-start-1">
                {LONGEST}
              </span>
              <span key={shownPath} className="nav-path col-start-1 row-start-1 truncate text-ash">
                {shownPath}
              </span>
            </span>
          </p>
        </div>

        <span aria-hidden className="mx-1.5 hidden h-5 w-px bg-rule lg:block" />

        <nav ref={navRef} aria-label="sections" className="relative hidden items-center lg:flex">
          {/* The lit pane under the current section. */}
          <span
            aria-hidden
            className="absolute top-1/2 left-0 h-8 rounded-full bg-pane shadow-[0_0_0_1px_var(--rule-hi),inset_0_1px_0_rgb(255_255_255/0.06)] transition-[transform,width,opacity] ease-(--ease-wake) motion-reduce:transition-[opacity]"
            style={{
              width: mark?.w ?? 0,
              transform: `translateX(${mark?.x ?? 0}px) translateY(-50%)`,
              opacity: onLink && mark ? 1 : 0,
              transitionDuration: onLink ? "360ms" : "var(--dur-sleep)",
            }}
          />
          {LINKS.map((s) => {
            const on = active === s.id;
            return (
              <a
                key={s.id}
                ref={(el) => {
                  linkRefs.current[s.id] = el;
                }}
                href={`#${s.id}`}
                aria-current={on ? "location" : undefined}
                className={`press relative inline-flex h-8 items-center rounded-full px-3.5 text-[14px] transition-colors duration-(--dur-hover) hover:text-chalk ${
                  on ? "text-chalk" : "text-ash"
                }`}
              >
                {s.name}
              </a>
            );
          })}
        </nav>

        <span aria-hidden className="mx-1.5 hidden h-5 w-px bg-rule lg:block" />

        <div className="ml-auto flex items-center gap-1.5 lg:ml-0">
          <a
            href={REPO}
            aria-label="kennel on GitHub"
            className="press hidden size-9 items-center justify-center rounded-full text-ash transition-colors duration-(--dur-hover) hover:bg-pane hover:text-chalk sm:inline-flex"
          >
            <GitHubMark className="size-[18px]" />
          </a>
          <ButtonLink href="#install" kind="porch" hotkey="d" className="rounded-full! pr-2.5 pl-4">
            get kennel
          </ButtonLink>
        </div>
      </div>
    </header>
  );
}
