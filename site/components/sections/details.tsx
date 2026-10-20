import { Tiles } from "@/components/details/tiles";
import { Section, Wrap } from "@/components/ui/frame";
import { SectionHead } from "@/components/ui/section-head";
import { SECTIONS } from "@/lib/sections";

// 08 Small things: eight tiles, each a crop of the app with one live bit
// (components/details/tiles.tsx).
export function Details() {
  return (
    <Section {...SECTIONS.details} className="pb-[clamp(5rem,9vw,8.5rem)]">
      <Wrap className="pt-[clamp(2.5rem,5vw,4.5rem)]">
        <SectionHead title={["The small things,", "done for you."]} />
        <Tiles />
      </Wrap>
    </Section>
  );
}
