import { AgentGrid } from "@/components/agents/grid";
import { Section, Wrap } from "@/components/ui/frame";
import { SectionHead } from "@/components/ui/section-head";
import { SECTIONS } from "@/lib/sections";

// 02 Any agent CLI: a heading, one line, then every CLI a tab can run as a
// grid out to the rails (components/agents/grid.tsx).

export function Agents() {
  return (
    <Section {...SECTIONS.agents} className="pb-[clamp(3rem,6vw,5rem)]">
      <Wrap className="pt-[clamp(2.5rem,5vw,4.5rem)]">
        <SectionHead title={["Any agent CLI."]} lede="Each tab runs the real one, exactly as it ships." />
        {/* The band reaches the rails: the Wrap's padding, taken back. */}
        <div className="-mx-5 mt-14 sm:-mx-8">
          <AgentGrid />
        </div>
      </Wrap>
    </Section>
  );
}
