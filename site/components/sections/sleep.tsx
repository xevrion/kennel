import { Lights } from "@/components/sleep/lights";
import { BandHead } from "@/components/ui/band";
import { Section } from "@/components/ui/frame";
import { SECTIONS } from "@/lib/sections";

// 04 Sleep: the kennel at night, every tab a window.
export function Sleep() {
  return (
    <Section {...SECTIONS.sleep}>
      <Lights
        head={
          <BandHead
            title={["Sixteen tabs.", "Three lights on."]}
            lede="Idle tabs stop and give their memory back. Press enter in one and it wakes, a claude or codex tab into its exact session."
          />
        }
      />
    </Section>
  );
}
