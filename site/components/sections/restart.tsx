import { Unplugged } from "@/components/restart/unplugged";
import { Dashes, Section, Wrap } from "@/components/ui/frame";
import { SectionHead } from "@/components/ui/section-head";
import { SECTIONS } from "@/lib/sections";

// 04 Restarts (DESIGN.md): the copy, then a band out to the rails with the
// control and two notes beside the drawing of kennel corded to the wall
// (components/restart/unplugged.tsx).
export function Restart() {
  return (
    <Section {...SECTIONS.restart} className="pb-[clamp(3rem,6vw,5rem)]">
      <Wrap className="pt-[clamp(2.5rem,5vw,4.5rem)]">
        <SectionHead
          title={["Pull the plug.", "Lose nothing."]}
          lede={
            <>
              Close it, reboot or <code className="t-code text-chalk">kill -9</code> it. Every tab comes
              back, and Claude and Codex resume their exact session.
            </>
          }
        />
        {/* The band reaches the rails: the Wrap's padding, taken back. */}
        <div className="relative -mx-5 mt-14 sm:-mx-8">
          <Dashes />
          <Unplugged />
          <Dashes />
        </div>
      </Wrap>
    </Section>
  );
}
