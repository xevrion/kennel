import { Plugged } from "@/components/agents/plugged";
import { Dashes, Section, Wrap } from "@/components/ui/frame";
import { SectionHead } from "@/components/ui/section-head";
import { SECTIONS } from "@/lib/sections";

// 02 Any agent CLI: a heading and one line, then a band out to the rails:
// the drawing of kennel wired to the CLIs it runs, and beside it three short
// notes split by dashed lines.

const NOTES = [
  { title: "Claude and Codex", text: "Resumed by their exact session id after a restart." },
  {
    title: "Presets",
    text: "opencode, gemini, grok, cursor, copilot, aider, kimi, amp, droid, crush, qwen, goose and more.",
    mono: true,
  },
  { title: "Anything else", text: "A shell, or a CLI kennel has never heard of." },
];

export function Agents() {
  return (
    <Section {...SECTIONS.agents} className="pb-[clamp(3rem,6vw,5rem)]">
      <Wrap className="pt-[clamp(2.5rem,5vw,4.5rem)]">
        <SectionHead title={["Any agent CLI."]} lede="Each tab runs the real one, exactly as it ships." />
        {/* The band reaches the rails: the Wrap's padding, taken back. */}
        <div className="relative -mx-5 mt-14 sm:-mx-8">
          <Dashes />
          <div className="grid lg:grid-cols-[1fr_340px]">
            <div className="flex items-center justify-center px-3 py-10 sm:px-10">
              <Plugged className="h-auto w-full max-w-[720px]" />
            </div>
            <ul className="relative flex flex-col">
              <Dashes vertical className="absolute inset-y-0 left-0 max-lg:hidden" />
              {NOTES.map((n, i) => (
                <li key={n.title} className="relative flex flex-1 flex-col justify-center px-6 py-7 sm:px-10">
                  <Dashes className={`absolute inset-x-0 top-0 ${i === 0 ? "lg:hidden" : ""}`} />
                  <h3 className="t-title text-[16px] text-chalk">{n.title}</h3>
                  <p className={`mt-1.5 ${n.mono ? "font-term text-[12.5px] leading-[1.7] text-ash" : "t-small"}`}>{n.text}</p>
                </li>
              ))}
            </ul>
          </div>
          <Dashes />
        </div>
      </Wrap>
    </Section>
  );
}
