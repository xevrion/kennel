import { Plugged } from "@/components/agents/plugged";
import { Band, BandHead, BandNote } from "@/components/ui/band";
import { Section, Wrap } from "@/components/ui/frame";
import { SECTIONS } from "@/lib/sections";

// 02 Any agent CLI: one band between the section's rules: the heading and
// three short notes, beside the drawing of kennel wired to the CLIs it runs.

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
    <Section {...SECTIONS.agents}>
      <Wrap>
        <Band
          side={
            <>
              <BandHead title={["Any agent CLI."]} lede="Each tab runs the real one, exactly as it ships." />
              {NOTES.map((n) => (
                <BandNote key={n.title} {...n} />
              ))}
            </>
          }
          art={<Plugged className="h-auto w-full max-w-[640px]" />}
        />
      </Wrap>
    </Section>
  );
}
