"use client";

import { useEffect, useState } from "react";
import { ThemeToggle } from "@/components/theme";
import { setActiveSection, useActiveSection } from "@/lib/active-section";
import { REPO, SECTIONS } from "@/lib/sections";
import { formatStars, useStars } from "@/lib/stars";
import "./download/download.css";
import { GitHubMark } from "./ui/arrow";
import { Wrap } from "./ui/frame";
import { Wordmark } from "./ui/wordmark";

// The nav: one slim bar across the page. The name on the left, the
// sections in the middle (the one you're reading in full white), and on the
// right GitHub, light or dark, and the way in. Over the hero it is clear;
// once the page moves under it, it turns to frosted glass with a hairline.

const LINKS = [SECTIONS.sessions, SECTIONS.restart, SECTIONS.sleep, SECTIONS.install];

export function SiteNav() {
  const active = useActiveSection();
  const [scrolled, setScrolled] = useState(false);
  const stars = useStars();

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

  return (
    <header
      className={`sticky top-0 z-40 h-14 border-b transition-[background-color,border-color,backdrop-filter] duration-300 ease-(--ease-ui) ${
        scrolled
          ? // A lighter glass over the moving hero: a smaller blur, and on a
            // phone a denser bar with none.
            "border-rule bg-background/70 backdrop-blur-md backdrop-saturate-150 pointer-coarse:bg-background/85 pointer-coarse:backdrop-blur-none pointer-coarse:backdrop-saturate-100"
          : "border-transparent"
      }`}
    >
      <Wrap className="grid h-full grid-cols-[1fr_auto] items-center lg:grid-cols-[1fr_auto_1fr]">
        <a
          href="#top"
          className="press -ml-1.5 flex h-9 w-fit items-center rounded-(--radius-control) px-1.5 pointer-coarse:h-11"
          aria-label="kennel, back to top"
        >
          <Wordmark size={20} />
        </a>

        <nav aria-label="sections" className="hidden items-center gap-1 lg:flex">
          {LINKS.map((s) => {
            const on = active === s.id;
            return (
              <a
                key={s.id}
                href={`#${s.id}`}
                aria-current={on ? "location" : undefined}
                className={`press inline-flex h-8 items-center rounded-full px-3 text-[13.5px] capitalize transition-colors duration-(--dur-hover) hover:text-chalk ${
                  on ? "text-chalk" : "text-ash"
                }`}
              >
                {s.name}
              </a>
            );
          })}
        </nav>

        <div className="flex items-center justify-end gap-0.5">
          {/* GitHub, and its stars once GitHub says how many (nothing
              extra before that, or if it never does). */}
          <a
            href={REPO}
            aria-label={stars ? `kennel on GitHub, ${stars} stars` : "kennel on GitHub"}
            className="press hidden h-9 min-w-9 items-center justify-center gap-1.5 rounded-full px-2 text-ash transition-colors duration-(--dur-hover) hover:bg-pane hover:text-chalk sm:inline-flex"
          >
            <GitHubMark className="size-[17px]" />
            {stars ? (
              <span className="dl-fade pr-0.5 font-mono text-[12.5px] tabular-nums">{formatStars(stars)}</span>
            ) : null}
          </a>
          <ThemeToggle />
          <a
            href="#install"
            className="press ml-2 inline-flex h-8 items-center rounded-full bg-primary px-3.5 text-[13px] font-medium text-primary-foreground transition-opacity duration-(--dur-hover) hover:opacity-85 pointer-coarse:h-11"
          >
            Get kennel
          </a>
        </div>
      </Wrap>
    </header>
  );
}
