import { NightDemo } from "@/components/night-demo";
import { Section, Wrap } from "@/components/ui/frame";
import { Reveal } from "@/components/ui/rise";
import { SectionHead } from "@/components/ui/section-head";
import { SECTIONS } from "@/lib/sections";

// 05 Sleep (DESIGN.md): the house on the left, the copy on the right. On a
// phone the copy comes first.
export function Sleep() {
  return (
    <Section {...SECTIONS.sleep} className="pb-[clamp(5rem,9vw,8.5rem)]">
      <Wrap className="grid grid-cols-1 items-center gap-14 pt-[clamp(2.5rem,5vw,4.5rem)] lg:grid-cols-[minmax(0,1.15fr)_minmax(0,1fr)] lg:gap-16">
        <div className="lg:order-2">
          <SectionHead
            title={["Sixteen tabs.", "Three lights on."]}
            lede={<>Idle tabs give their memory back, and wake into the same session.</>}
          />
        </div>
        <Reveal className="min-w-0 lg:order-1">
          <NightDemo />
        </Reveal>
      </Wrap>
    </Section>
  );
}
