import { PlugDemo } from "@/components/plug-demo";
import { Section, Wrap } from "@/components/ui/frame";
import { Reveal } from "@/components/ui/rise";
import { SectionHead } from "@/components/ui/section-head";
import { SECTIONS } from "@/lib/sections";

// 04 Restarts (DESIGN.md): the copy, then the plug under it.
export function Restart() {
  return (
    <Section {...SECTIONS.restart} className="pb-[clamp(5rem,9vw,8.5rem)]">
      <Wrap className="flex flex-col items-center gap-14 pt-[clamp(2.5rem,5vw,4.5rem)]">
        <SectionHead
          title={["Pull the plug.", "Lose nothing."]}
          lede={
            <>
              Close it, reboot or <code className="t-code text-chalk">kill -9</code> it. Every tab comes
              back, and Claude and Codex resume their exact session.
            </>
          }
        />
        <Reveal className="w-full max-w-[720px] min-w-0">
          <PlugDemo />
        </Reveal>
      </Wrap>
    </Section>
  );
}
