"use client";

import { useEffect, useState } from "react";
import { setActiveSection, useActiveSection } from "@/lib/active-section";
import { REPO, SECTIONS } from "@/lib/sections";
import { GitHubMark } from "./ui/arrow";
import { ButtonLink } from "./ui/button";
import { Wordmark } from "./ui/wordmark";

// The nav reads like the top of a kennel pane: the name, then where you are
// as a path (~/sessions), then the way out. It is a translucent layer, so
// the wall and the porchlight show through it as the page passes under.

const LINKS = [SECTIONS.sessions, SECTIONS.restart, SECTIONS.sleep, SECTIONS.install];
const NAMES: Record<string, string> = Object.fromEntries(Object.values(SECTIONS).map((s) => [s.id, s.name]));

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
  // Keep the last name while the path fades out, so it fades as words
  // instead of blinking empty first.
  const [lastPath, setLastPath] = useState(path);
  if (path && path !== lastPath) setLastPath(path);
  const shownPath = path || lastPath;

  return (
    <header
      className={`sticky top-0 z-40 border-b bg-night/72 backdrop-blur-[16px] backdrop-saturate-150 transition-colors duration-200 ${
        scrolled ? "border-rule" : "border-transparent"
      }`}
    >
      <div className="mx-auto flex h-14 w-full max-w-[1232px] items-center gap-5 px-5 sm:px-8">
        <a href="#top" className="-m-1 flex items-center rounded-(--radius-chip) p-1" aria-label="kennel, back to top">
          <Wordmark size={24} />
        </a>
        {/* The path only shows once there is somewhere to be: a bare "~/"
            at the top read as a placeholder. */}
        <p
          className={`t-label hidden min-w-0 items-center text-smoke transition-opacity duration-(--dur-wake) ease-(--ease-wake) md:flex ${
            path ? "opacity-100" : "opacity-0"
          }`}
          aria-hidden={!path}
        >
          <span>~/</span>
          <span key={shownPath} className="nav-path truncate text-ash">
            {shownPath}
          </span>
        </p>
        {/* Links carry their own 32 px box, so the hit area is generous and
            the focus ring sits around the word with room, on the control
            radius, instead of hugging the letters. */}
        <nav aria-label="sections" className="-mr-2 ml-auto hidden items-center gap-2 lg:flex">
          {LINKS.map((s) => (
            <a
              key={s.id}
              href={`#${s.id}`}
              aria-current={active === s.id ? "location" : undefined}
              className={`inline-flex h-8 items-center rounded-(--radius-control) px-2 text-[14px] transition-colors duration-(--dur-hover) hover:text-chalk ${
                active === s.id ? "text-chalk" : "text-ash"
              }`}
            >
              {s.name}
            </a>
          ))}
        </nav>
        <div className="ml-auto flex items-center gap-2 lg:ml-2">
          <span className="hidden sm:contents">
            <ButtonLink href={REPO} kind="pane" icon={<GitHubMark className="size-4" />}>
              GitHub
            </ButtonLink>
          </span>
          <ButtonLink href="#install" kind="porch" hotkey="d">
            get kennel
          </ButtonLink>
        </div>
      </div>
    </header>
  );
}
