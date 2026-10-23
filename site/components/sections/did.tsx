import { DidBand } from "@/components/did/band";
import { Section, Wrap } from "@/components/ui/frame";
import { SECTIONS } from "@/lib/sections";

// 01 Take it back: the three things kennel is built around, in one band that
// runs out to the rails, split by dashed lines. The heading's words pick
// which one plays (components/did/band.tsx). The limits of each live in the
// FAQ.

export function Did() {
  return (
    <Section {...SECTIONS.did} className="pb-[clamp(3rem,6vw,5rem)]">
      <Wrap className="pt-[clamp(2.5rem,5vw,4.5rem)]">
        <DidBand />
      </Wrap>
    </Section>
  );
}
