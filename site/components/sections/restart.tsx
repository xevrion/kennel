import { Unplugged } from "@/components/restart/unplugged";
import { BandHead } from "@/components/ui/band";
import { Section, Wrap } from "@/components/ui/frame";
import { SECTIONS } from "@/lib/sections";

// 04 Restarts (DESIGN.md): one band between the section's rules: the
// heading, what just happened and two notes, beside the drawing of kennel
// corded to the wall (components/restart/unplugged.tsx).
export function Restart() {
  return (
    <Section {...SECTIONS.restart}>
      <Wrap>
        <Unplugged
          head={
            <BandHead
              title={["Pull the plug.", "Lose nothing."]}
              lede="Close it, reboot or kill -9 it. Every tab comes back, and Claude and Codex resume their exact session."
            />
          }
        />
      </Wrap>
    </Section>
  );
}
