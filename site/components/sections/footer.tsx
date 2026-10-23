import { Dashes, LitMark, Stripes } from "@/components/ui/frame";
import { Glow } from "@/components/ui/glow";
import { StatusMark } from "@/components/ui/marks";
import { Wordmark } from "@/components/ui/wordmark";
import { RAILS_WIDE } from "@/lib/rails";
import { REPO } from "@/lib/sections";

// The footer: one more band, rail to rail. The logo, what kennel is and
// where it runs on the left; the links on the right. Under it, "kennel"
// as large as the rails allow, with the footer's own light running
// inside its letters (screen-blended in the light, multiplied
// in the dark, so outside them is exactly the page). It stands on the
// page's bottom edge, its feet cut by it.

const COLUMNS = [
  {
    title: "On this page",
    links: [
      ["Sessions", "#sessions"],
      ["Restarts", "#restart"],
      ["Sleep", "#sleep"],
      ["Install", "#install"],
      ["Questions", "#faq"],
    ],
  },
  {
    title: "Project",
    links: [
      ["GitHub", REPO],
      ["Guide", `${REPO}/blob/main/desktop/README.md`],
      ["Changelog", `${REPO}/blob/main/CHANGELOG.md`],
      ["Issues", `${REPO}/issues`],
    ],
  },
  {
    title: "Legal",
    links: [
      ["Privacy", `${REPO}/blob/main/PRIVACY.md`],
      ["MIT license", `${REPO}/blob/main/LICENSE`],
    ],
  },
] as const;

const SYSTEMS = [
  { name: "linux", state: "ready", ready: true },
  { name: "macos", state: "in testing", ready: false },
  { name: "windows", state: "in testing", ready: false },
];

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

        <div className="grid lg:grid-cols-[360px_1fr]">
          <div className="relative flex flex-col gap-5 px-6 pt-9 pb-8 sm:px-10">
            <Dashes vertical className="absolute inset-y-0 right-0 max-lg:hidden" />
            {/* The logo is 22px tall; its hit area reaches 44 without moving it. */}
            <a
              href="#top"
              aria-label="kennel, back to the top"
              className="press relative inline-flex self-start rounded-(--radius-control) before:absolute before:-inset-x-2 before:-inset-y-[11px] before:content-['']"
            >
              <Wordmark size={22} />
            </a>
            <p className="max-w-[30ch] text-[15px] leading-[1.55] text-pretty text-ash">
              Every coding agent you run, in one window. Free and MIT licensed, with no account and no telemetry.
            </p>
            <ul aria-label="where kennel runs" className="t-label flex flex-col gap-1.5">
              {SYSTEMS.map((s) => (
                <li key={s.name} className="flex h-6 items-center gap-2">
                  {/* One box for both marks, so the names after them line up. */}
                  <span className="flex w-2.5 flex-none justify-center">
                    {s.ready ? <LitMark lit size={8} /> : <StatusMark status="asleep" label={false} />}
                  </span>
                  <span className={s.ready ? "text-chalk" : "text-ash"}>
                    {s.name} <span className="text-smoke">·</span> {s.state}
                  </span>
                </li>
              ))}
            </ul>
          </div>

          <div className="relative flex flex-col justify-between gap-8 px-6 pt-9 pb-8 sm:px-10">
            <Dashes className="absolute inset-x-0 top-0 lg:hidden" />
            <nav aria-label="links" className="grid grid-cols-2 gap-x-6 gap-y-8 sm:grid-cols-3">
              {COLUMNS.map((c) => (
                <div key={c.title}>
                  <h2 className="t-label text-smoke">{c.title}</h2>
                  {/* Under a finger each link is a 44px row. */}
                  <ul className="mt-3 flex flex-col gap-2 pointer-coarse:gap-0">
                    {c.links.map(([label, href]) => (
                      <li key={label}>
                        <a
                          className="press inline-block rounded-(--radius-key) text-[15px] text-ash transition-colors duration-(--dur-hover) hover:text-chalk pointer-coarse:inline-flex pointer-coarse:h-11 pointer-coarse:items-center"
                          href={href}
                        >
                          {label}
                        </a>
                      </li>
                    ))}
                  </ul>
                </div>
              ))}
            </nav>
            <p className="t-small max-w-[60ch] text-smoke">
              kennel is an independent project, not affiliated with Anthropic, OpenAI or Google. Claude Code, Codex, Gemini
              and their logos are their trademarks.
            </p>
          </div>
        </div>

        {/* The word, its light inside it, standing on the page's edge. */}
        <div aria-hidden className="relative isolate overflow-hidden select-none">
          <Dashes className="absolute inset-x-0 top-0 z-10" />
          <div className="relative mt-6 h-[min(23vw,296px)] sm:mt-8">
            <div className="absolute inset-0">
              <Glow seed="footer" span={2.6} />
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
