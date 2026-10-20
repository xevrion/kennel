import { Bot, Cpu, Star, Terminal } from "lucide-react";
import { Section, Wrap } from "@/components/ui/frame";
import { AgentGlyph } from "@/components/ui/marks";
import { Marquee } from "@/components/ui/marquee";
import { SECTIONS } from "@/lib/sections";

// 02 Any agent CLI: one line, then a band of the CLIs a tab can run. claude
// and codex carry their own glyphs, the presets carry the marks kennel draws
// for them (src/agents.rs: bot unless the preset names another), and the
// shells the shell glyph. The band eases to a stop under the pointer.

type Mark = "claude" | "codex" | "shell" | "bot" | "star" | "cpu" | "terminal" | "pi";

const CLIS: { name: string; mark: Mark }[] = [
  { name: "claude", mark: "claude" },
  { name: "codex", mark: "codex" },
  // Ordered so no two bot marks touch, which read as a repeated filler icon.
  { name: "opencode", mark: "bot" },
  { name: "gemini", mark: "star" },
  { name: "grok", mark: "bot" },
  { name: "cursor", mark: "cpu" },
  { name: "copilot", mark: "bot" },
  { name: "aider", mark: "terminal" },
  { name: "kimi", mark: "bot" },
  { name: "agy", mark: "star" },
  { name: "amp", mark: "bot" },
  { name: "pi", mark: "pi" },
  { name: "droid", mark: "bot" },
  { name: "bash", mark: "shell" },
  { name: "devin", mark: "bot" },
  { name: "zsh", mark: "shell" },
  { name: "crush", mark: "bot" },
  { name: "fish", mark: "shell" },
  { name: "qwen", mark: "bot" },
  { name: "goose", mark: "terminal" },
  { name: "kilo", mark: "bot" },
];

function Glyph({ mark }: { mark: Mark }) {
  if (mark === "claude" || mark === "codex" || mark === "shell" || mark === "pi") return <AgentGlyph agent={mark} />;
  const Icon = { bot: Bot, star: Star, cpu: Cpu, terminal: Terminal }[mark];
  // Same 1.5 px stroke as the drawn glyphs beside them.
  return <Icon aria-hidden className="size-3.5 flex-none" strokeWidth={1.5} absoluteStrokeWidth />;
}

// A chip is a pane: 36 px, radius 6, graphite, a 1 px ring drawn inside its
// edge (so it lands on whole pixels and the chip stays 36 px) and the lit
// top edge every page surface has. The glyph side gets 2 px less padding,
// so the chip looks even.
const CHIP =
  "t-label flex h-9 flex-none items-center gap-2 rounded-(--radius-chip) transition-[color,box-shadow] duration-(--dur-hover) ease-(--ease-ui)";

export function Agents() {
  return (
    <Section {...SECTIONS.agents} className="pb-[clamp(3rem,6vw,4.5rem)]">
      <Wrap className="pt-3">
        <p className="t-body max-w-[58ch]">
          <b>Each tab runs the real CLI, exactly as it ships.</b> Claude Code and Codex resume by their exact
          session id; the others continue their latest session in the folder, or start fresh.
        </p>
      </Wrap>
      <Marquee className="mt-8" speed={26} gap={10} fade={64}>
        {CLIS.map((c) => (
          <span
            key={c.name}
            data-chip
            className={`${CHIP} group/chip bg-graphite pr-3.5 pl-3 text-ash shadow-[inset_0_0_0_1px_var(--rule),inset_0_1px_0_rgb(255_255_255/0.035)] hover:text-chalk hover:shadow-[inset_0_0_0_1px_var(--rule-hi),inset_0_1px_0_rgb(255_255_255/0.05)]`}
          >
            <span className="text-smoke transition-colors duration-(--dur-hover) ease-(--ease-ui) group-hover/chip:text-chalk">
              <Glyph mark={c.mark} />
            </span>
            {c.name}
          </span>
        ))}
        <span
          data-chip
          className={`${CHIP} border border-dashed border-rule-hi px-3.5 text-smoke hover:text-ash`}
        >
          any other cli
        </span>
      </Marquee>
    </Section>
  );
}
