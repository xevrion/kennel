import { ToastStack } from "@/components/toast-stack";
import { Section, Wrap } from "@/components/ui/frame";
import { Keys } from "@/components/ui/keys";
import { Reveal } from "@/components/ui/rise";
import { SectionHead } from "@/components/ui/section-head";
import { SECTIONS } from "@/lib/sections";

// 06 Needs you (DESIGN.md): copy on the left, the notifications on the right.
export function NeedsYou() {
  return (
    <Section {...SECTIONS.needs} className="pb-[clamp(5rem,9vw,8.5rem)]">
      <Wrap className="grid grid-cols-1 items-center gap-14 pt-[clamp(2.5rem,5vw,4.5rem)] lg:grid-cols-[minmax(0,1fr)_minmax(0,1.15fr)] lg:gap-16">
        <SectionHead
          title={["Know which one", "needs you."]}
          lede={
            <>
              Every tab shows when its agent is working, done or waiting. <Keys keys="alt+u" /> jumps to
              the one that has waited longest.
            </>
          }
        />
        <Reveal className="min-w-0">
          <ToastStack />
        </Reveal>
      </Wrap>
    </Section>
  );
}
