import { Plugged } from "@/components/agents/plugged";
import { Band, BandHead, BandNote } from "@/components/ui/band";
import { Section } from "@/components/ui/frame";
import { SECTIONS } from "@/lib/sections";

// 01 Any agent CLI: one band between the section's rules: the heading and
// three short notes, beside the drawing of kennel wired to the CLIs it runs.

const NOTES = [
  { title: "Claude and Codex", text: "Resumed by their exact session id after a restart." },
  {
    title: "Presets",
    text: "OpenCode, Gemini CLI, Grok Build, Cursor CLI (legacy), GitHub Copilot CLI, Aider, Kimi Code CLI, Amp, Droid CLI, Crush, Qwen Code, goose and more.",
    mono: true,
  },
  {
    title: "Waking the others",
    text: "Qwen Code, Pi, goose, Grok Build and GitHub Copilot CLI wake into a session id Kennel gives them. Most others continue their folder's latest session, and the rest start a new one. Checked against each CLI's docs, not run with each one.",
  },
  { title: "Anything else", text: "A shell, or a CLI Kennel has never heard of." },
];

export function Agents() {
  return (
    <Section {...SECTIONS.agents}>
      <Band
        glow="agents"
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
    </Section>
  );
}
