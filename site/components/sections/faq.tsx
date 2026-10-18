import { Section, Wrap } from "@/components/ui/frame";
import { Keys } from "@/components/ui/keys";
import { SectionHead } from "@/components/ui/section-head";
import { REPO, SECTIONS } from "@/lib/sections";

// 10 Questions: the heading stays put on wide screens while the list
// scrolls. Each answer opens with the height animation from globals.css
// (::details-content) and fades in under it; the plus turns into a cross.
const FAQ: { q: string; a: React.ReactNode }[] = [
  {
    q: "Does kennel change my Claude or Codex settings?",
    a: (
      <>
        No. kennel never writes to <span className="t-code text-chalk/90">~/.claude</span> or{" "}
        <span className="t-code text-chalk/90">~/.codex</span>, installs no hooks and never reads your login. Working
        and waiting come from what the CLIs already print.
      </>
    ),
  },
  {
    q: "Do I need an account?",
    a: "No. There is no account, no telemetry and no server. kennel's own code opens no network connections. Your agents talk to their servers as they would in any terminal.",
  },
  {
    q: "Which agents does it work with?",
    a: "Claude Code and Codex resume by their exact session id. There are presets for opencode, gemini, aider, cursor, copilot, qwen, pi and crush, and you can add any other CLI. Plain shell tabs work too.",
  },
  {
    q: "What happens when I close a tab?",
    a: (
      <>
        Nothing is deleted. Transcripts belong to Claude and Codex. <Keys keys="ctrl+shift+t" /> brings the tab back
        into the same session, and the last 20 wait under “recently closed”.
      </>
    ),
  },
  {
    q: "Is it a real terminal?",
    a: "Yes. Each tab is a full terminal drawn on the GPU, with scrollback, find, links and color emoji. It is built with Rust and GPUI.",
  },
];

export function Faq() {
  return (
    <Section {...SECTIONS.faq} className="pb-[clamp(5rem,9vw,8.5rem)]">
      <Wrap className="grid grid-cols-1 gap-10 pt-[clamp(2.5rem,5vw,4.5rem)] lg:grid-cols-[1fr_1.5fr] lg:gap-12">
        <div className="lg:sticky lg:top-28 lg:self-start">
          <SectionHead title={["Fair questions."]} />
          <p className="t-small mt-5 text-smoke">
            Something else?{" "}
            <a
              className="rounded-(--radius-key) text-ash underline decoration-rule-hi underline-offset-4 transition-colors duration-(--dur-hover) hover:text-chalk hover:decoration-ash"
              href={`${REPO}/issues`}
            >
              Ask on GitHub
            </a>
            .
          </p>
        </div>
        <div className="border-b border-rule">
          {FAQ.map((f) => (
            <details key={f.q} className="group border-t border-rule">
              <summary className="-mx-3 flex cursor-pointer list-none items-center gap-4 rounded-(--radius-control) px-3 py-5 text-[17px] leading-[1.4] font-medium tracking-[-0.006em] text-chalk select-none [&::-webkit-details-marker]:hidden">
                <span className="text-pretty">{f.q}</span>
                <svg
                  viewBox="0 0 16 16"
                  className="ml-auto size-4 flex-none text-smoke transition-[transform,color] duration-200 ease-(--ease-ui) group-open:rotate-45 group-hover:text-chalk"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth={1.5}
                  strokeLinecap="round"
                  aria-hidden
                >
                  <path d="M8 3v10M3 8h10" />
                </svg>
              </summary>
              <p className="t-small max-w-[58ch] pr-8 pb-6 text-[15px]-translate-y-1 opacity-0 transition-[opacity,translate] duration-200 ease-(--ease-ui) group-open:translate-y-0 group-open:opacity-100 group-open:delay-75 motion-reduce:translate-y-0">
                {f.a}
              </p>
            </details>
          ))}
        </div>
      </Wrap>
    </Section>
  );
}
