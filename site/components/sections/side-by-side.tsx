import { SideBand } from "@/components/side/band";
import { Section } from "@/components/ui/frame";
import { SECTIONS } from "@/lib/sections";

// 07 Side by side: split view, workspaces, races, peek, the mini window,
// ports and changes on rows, and another account at the limit, each drawn
// as the app is now (components/side).
export function SideBySide() {
  return (
    <Section {...SECTIONS.side}>
      <SideBand />
    </Section>
  );
}
