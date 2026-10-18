import { Bot, Cpu, Star, Terminal } from "lucide-react";
import { Section, Wrap } from "@/components/ui/frame";
import { AgentGlyph } from "@/components/ui/marks";
import { Marquee } from "@/components/ui/marquee";
import { SECTIONS } from "@/lib/sections";

// 01 Any agent CLI: one line, then a band of the CLIs a tab can run. claude
// and codex carry their own glyphs, the presets carry the marks kennel draws
// for them (src/agents.rs: bot unless the preset names another), and the
// shells the shell glyph. The band eases to a stop under the pointer.

type Mark = "claude" | "codex" | "shell" | "bot" | "star" | "cpu" | "terminal" | "pi";

const CLIS: { name: string; mark: Mark }[] = [
  { name: "claude", mark: "claude" },
  { name: "codex", mark: "codex" },
  { name: "opencode", mark: "bot" },
  { name: "gemini", mark: "star" },
  { name: "aider", mark: "terminal" },
  { name: "cursor", mark: "cpu" },
  { name: "copilot", mark: "bot" },
  { name: "qwen", mark: "bot" },
  { name: "pi", mark: "pi" },
  { name: "crush", mark: "bot" },
  { name: "bash", mark: "shell" },
  { name: "zsh", mark: "shell" },
  { name: "fish", mark: "shell" },
];

function Glyph({ mark }: { mark: Mark }) {
  if (mark === "claude" || mark === "codex" || mark === "shell") return <AgentGlyph agent={mark} />;
  if (mark === "pi")
    return (
      <span aria-hidden className="flex size-3.5 flex-none items-center justify-center font-sans text-[13px] leading-none">
        π
      </span>
    );
  const Icon = { bot: Bot, star: Star, cpu: Cpu, terminal: Terminal }[mark];
  // Same 1.5 px stroke as the drawn glyphs beside them.
  return <Icon aria-hidden className="size-3.5 flex-none" strokeWidth={1.5} absoluteStrokeWidth />;
}

const CHIP =
  "t-label flex h-9 flex-none items-center gap-2 rounded-(--radius-chip) px-3.5 transition-[color,box-shadow] duration-(--dur-hover) ease-(--ease-ui)";

export function Agents() {
  return (
    <Section {...SECTIONS.agents} className="pb-[clamp(3rem,6vw,4.5rem)]">
      <Wrap className="pt-3">
        <p className="t-body max-w-[58ch]">
          <b>Each tab runs the real CLI, exactly as it ships.</b> Claude Code and Codex resume by their exact
          session id; the rest start in the right folder.
        </p>
      </Wrap>
      <Marquee className="mt-8" speed={26} gap={10} fade={96}>
        {CLIS.map((c) => (
          <span
            key={c.name}
            className={`${CHIP} group/chip bg-graphite text-ash shadow-[0_0_0_1px_var(--rule)] hover:text-chalk hover:shadow-[0_0_0_1px_var(--rule-hi)]`}
          >
            <span className="text-smoke transition-colors duration-(--dur-hover) group-hover/chip:text-chalk">
              <Glyph mark={c.mark} />
            </span>
            {c.name}
          </span>
        ))}
        <span className={`${CHIP} border border-dashed border-rule-hi text-smoke hover:text-ash`}>any other cli</span>
      </Marquee>
    </Section>
  );
}
