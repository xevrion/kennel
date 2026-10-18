import { CarvedWordmark } from "@/components/footer/carved";
import { LitMark, Wrap } from "@/components/ui/frame";
import { StatusMark } from "@/components/ui/marks";
import { Wordmark } from "@/components/ui/wordmark";
import { REPO } from "@/lib/sections";

// The footer: logo and the trademark line, links, where kennel runs today
// (written like a tab list, in the marks' own meanings), and "kennel"
// carved out of panes, standing whole on the page's bottom edge.

const LINKS = [
  ["GitHub", REPO],
  ["Guide", `${REPO}/blob/main/desktop/README.md`],
  ["Changelog", `${REPO}/blob/main/CHANGELOG.md`],
  ["Privacy", `${REPO}/blob/main/PRIVACY.md`],
  ["MIT license", `${REPO}/blob/main/LICENSE`],
] as const;

const SYSTEMS = [
  { name: "linux", state: "ready", ready: true },
  { name: "macos", state: "in testing", ready: false },
  { name: "windows", state: "in testing", ready: false },
];

export function Footer() {
  return (
    <footer className="relative overflow-hidden border-t border-rule">
      <Wrap className="grid gap-x-10 gap-y-8 pt-12 sm:pt-14 md:grid-cols-[1fr_auto]">
        <div>
          <a href="#top" aria-label="kennel, back to the top" className="inline-flex rounded-(--radius-control)">
            <Wordmark size={22} />
          </a>
          <p className="t-small mt-4 max-w-[52ch] text-smoke">
            kennel is an independent project, not affiliated with Anthropic or OpenAI. Claude Code and Codex are their
            trademarks.
          </p>
        </div>
        <nav aria-label="links" className="md:pt-0.5">
          <ul className="t-small flex flex-wrap gap-x-4 gap-y-2 sm:gap-x-6">
            {LINKS.map(([label, href]) => (
              <li key={label}>
                <a
                  className="rounded-(--radius-key) text-ash transition-colors duration-(--dur-hover) hover:text-chalk"
                  href={href}
                >
                  {label}
                </a>
              </li>
            ))}
          </ul>
        </nav>
        <ul aria-label="where kennel runs" className="t-label flex flex-wrap gap-x-6 gap-y-2 md:col-span-2">
          {SYSTEMS.map((s) => (
            <li key={s.name} className="flex h-6 items-center gap-2">
              {s.ready ? <LitMark lit size={8} /> : <StatusMark status="asleep" label={false} />}
              <span className={s.ready ? "text-ash" : "text-smoke"}>
                {s.name} <span className="text-smoke">·</span> {s.state}
              </span>
            </li>
          ))}
        </ul>
      </Wrap>
      <Wrap className="mt-14 pb-2 sm:mt-20">
        <CarvedWordmark />
      </Wrap>
    </footer>
  );
}
