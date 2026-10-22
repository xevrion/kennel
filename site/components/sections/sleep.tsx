import { NightDemo } from "@/components/night-demo";
import { Section, Wrap } from "@/components/ui/frame";
import { Reveal } from "@/components/ui/rise";
import { SectionHead } from "@/components/ui/section-head";
import { SECTIONS } from "@/lib/sections";

// 05 Sleep (DESIGN.md): the copy, then the house under it.
export function Sleep() {
  return (
    <Section {...SECTIONS.sleep} className="pb-[clamp(5rem,9vw,8.5rem)]">
      <Wrap className="flex flex-col items-center gap-14 pt-[clamp(2.5rem,5vw,4.5rem)]">
        <div>
          <SectionHead
            title={["Sixteen tabs.", "Three lights on."]}
            lede={<>Idle tabs give their memory back, and wake into the same session.</>}
          />
        </div>
        <Reveal className="w-full max-w-[560px] min-w-0">
          <NightDemo />
        </Reveal>
      </Wrap>
    </Section>
  );
}
