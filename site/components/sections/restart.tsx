import { Unplugged } from "@/components/restart/unplugged";
import { BandHead } from "@/components/ui/band";
import { Section } from "@/components/ui/frame";
import { SECTIONS } from "@/lib/sections";

// 04 Restarts (DESIGN.md): one band between the section's rules: the
// heading, what just happened and three notes, beside the drawing of kennel
// corded to the wall (components/restart/unplugged.tsx).
export function Restart() {
  return (
    <Section {...SECTIONS.restart}>
      <Unplugged
        head={
          <BandHead
            title={["Pull the plug.", "Keep every session."]}
            lede="Quit, reboot or kill -9 it. Every tab comes back, and Claude and Codex resume their exact session. A turn that was running stops; a claude tab says so when its transcript shows the turn unfinished, and kennel usually offers to continue it."
          />
        }
      />
    </Section>
  );
}
