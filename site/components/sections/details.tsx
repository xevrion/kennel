import { Tiles } from "@/components/details/tiles";
import { Section } from "@/components/ui/frame";
import { SECTIONS } from "@/lib/sections";

// 07 Small things: the heading and ten crops of the app
// (components/details/tiles.tsx).
export function Details() {
  return (
    <Section {...SECTIONS.details}>
      <Tiles />
    </Section>
  );
}
