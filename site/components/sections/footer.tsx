import { Arrow } from "@/components/ui/arrow";
import { Dashes, Stripes } from "@/components/ui/frame";
import { Glow } from "@/components/ui/glow";
import { Wordmark } from "@/components/ui/wordmark";
import { RAILS_WIDE } from "@/lib/rails";
import { REPO } from "@/lib/sections";

// The footer: one more band, rail to rail, in the numbers' language. Four
// dashed cells, one per place to go next, each a big name with what it
// is under it; a quiet row with the logo and the legal links; the
// trademark line. Under it, "kennel" as large as the rails allow, with the
// footer's own light running inside its letters (screen-blended in the
// light, multiplied in the dark, so outside them is exactly the page). It
// stands on the page's bottom edge, its feet cut by it. No list of this
// page's sections: the nav already is one.

const PLACES = [
  { name: "GitHub", what: "The source, MIT licensed", href: REPO },
  { name: "Guide", what: "Every key and setting", href: `${REPO}/blob/main/desktop/README.md` },
  { name: "Changelog", what: "What changed, release by release", href: `${REPO}/blob/main/CHANGELOG.md` },
  { name: "Issues", what: "Say what breaks", href: `${REPO}/issues` },
];

const LEGAL = [
  ["Install", "#install"],
  // The README's install section ends with the uninstall commands.
  ["Uninstall", `${REPO}/blob/main/README.md#install`],
  ["Privacy", `${REPO}/blob/main/PRIVACY.md`],
  ["MIT license", `${REPO}/blob/main/LICENSE`],
] as const;

// The giant word: one size for the fill, the light and the outline.
const WORD = "text-[min(29vw,372px)] leading-[0.76] font-semibold tracking-[-0.055em]";

export function Footer() {
  return (
    <footer className="relative overflow-hidden">
      <Stripes seed="footer" />
      <div className={`${RAILS_WIDE} relative`}>
        {/* The rails go on to the bottom of the page. */}
        <Dashes vertical className="absolute inset-y-0 left-0 z-10" />
        <Dashes vertical className="absolute inset-y-0 right-0 z-10" />

        <nav aria-label="Kennel elsewhere" className="grid grid-cols-2 lg:grid-cols-4">
          {PLACES.map((place, i) => (
            <a
              key={place.name}
              href={place.href}
              className="group/place focus-inset relative flex flex-col px-6 pt-8 pb-7 transition-colors duration-(--dur-hover) hover:bg-foreground/[0.03] sm:px-10 sm:pt-10"
            >
              {i % 2 === 0 && <Dashes vertical className="absolute inset-y-0 right-0" />}
              {i === 1 && <Dashes vertical className="absolute inset-y-0 right-0 max-lg:hidden" />}
              {i > 1 && <Dashes className="absolute inset-x-0 top-0 lg:hidden" />}
              <span className="flex items-center gap-2 font-sans text-[clamp(1.375rem,1.1rem+0.9vw,1.75rem)] leading-none font-medium tracking-[-0.03em] text-chalk">
                {place.name}
                {/* It leaves the page, so it nudges the way it points. */}
                <span className="text-smoke transition-[translate,color] duration-150 ease-(--ease-ui) group-hover/place:translate-x-[2px] group-hover/place:-translate-y-[2px] group-hover/place:text-chalk">
                  <Arrow dir="up-right" className="size-4" />
                </span>
              </span>
              <span className="t-small mt-2.5 max-w-[24ch] text-smoke">{place.what}</span>
            </a>
          ))}
        </nav>

        <div className="relative flex flex-wrap items-center justify-between gap-x-8 gap-y-4 px-6 py-5 sm:px-10">
          <Dashes className="absolute inset-x-0 top-0" />
          <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
            {/* The logo is 22px tall; its hit area reaches 44 without moving it. */}
            <a
              href="#top"
              aria-label="Kennel, back to the top"
              className="press relative inline-flex rounded-(--radius-control) before:absolute before:-inset-x-2 before:-inset-y-[11px] before:content-['']"
            >
              <Wordmark size={20} />
            </a>
            <p className="t-small text-ash">Every coding agent you run, in one window.</p>
          </div>
          <ul className="flex flex-wrap items-center gap-x-6 gap-y-1">
            {LEGAL.map(([label, href]) => (
              <li key={label}>
                <a
                  className="press inline-flex rounded-(--radius-key) text-[14px] text-ash transition-colors duration-(--dur-hover) hover:text-chalk pointer-coarse:h-11 pointer-coarse:items-center"
                  href={href}
                >
                  {label}
                </a>
              </li>
            ))}
          </ul>
        </div>

        <div className="relative px-6 py-4 sm:px-10">
          <Dashes className="absolute inset-x-0 top-0" />
          <p className="text-[12.5px] leading-[1.55] text-smoke">
            Kennel is an independent project, not affiliated with Anthropic, OpenAI or Google. Claude Code, Codex, Gemini and
            their logos are their trademarks.
          </p>
        </div>

        {/* The word, its light inside it, standing on the page's edge. */}
        <div aria-hidden className="relative isolate overflow-hidden select-none">
          <Dashes className="absolute inset-x-0 top-0 z-10" />
          <div className="relative mt-6 h-[min(23vw,296px)] sm:mt-8">
            {/* On the page's own ground, so its shade on paper (globals.css,
                .field-shade) is what shows through the letters, a little
                deeper than elsewhere. */}
            <div className="absolute inset-0 bg-background [--shade:0.5]">
              <Glow seed="footer" span={2.6} liveAt={0.5} />
            </div>
            {/* A faint floor, so the letters still read where the light is
                dark. */}
            <div className="absolute inset-0 bg-foreground/[0.09]" />
            {/* White letters on the page's black, multiplied (or black on
                white, screened) keep the light inside the letters only. No
                outline: a stroke would trace the font's overlapping
                contours, seams where the n's arch meets its stem. */}
            <div
              className={`absolute inset-0 flex justify-center bg-background font-sans text-foreground mix-blend-screen dark:mix-blend-multiply ${WORD}`}
            >
              kennel
            </div>
          </div>
        </div>
      </div>
    </footer>
  );
}
