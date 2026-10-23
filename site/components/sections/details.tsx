import { SmallThings } from "@/components/details/small-things";
import { Section } from "@/components/ui/frame";
import { SECTIONS } from "@/lib/sections";

// 07 Small things: the heading beside eight small drawings
// (components/details/small-things.tsx).
export function Details() {
  return (
    <Section {...SECTIONS.details}>
      <SmallThings />
    </Section>
  );
}
