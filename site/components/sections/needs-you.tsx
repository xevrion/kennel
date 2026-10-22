import { ToastStack } from "@/components/toast-stack";
import { Section, Wrap } from "@/components/ui/frame";
import { Keys } from "@/components/ui/keys";
import { Reveal } from "@/components/ui/rise";
import { SectionHead } from "@/components/ui/section-head";
import { SECTIONS } from "@/lib/sections";

// 06 Needs you (DESIGN.md): the copy, then the notifications under it.
export function NeedsYou() {
  return (
    <Section {...SECTIONS.needs} className="pb-[clamp(5rem,9vw,8.5rem)]">
      <Wrap className="flex flex-col items-center gap-14 pt-[clamp(2.5rem,5vw,4.5rem)]">
        <SectionHead
          title={["Know which one", "needs you."]}
          lede={
            <>
              Every tab shows when its agent is working, done or waiting. <Keys keys="alt+u" /> jumps to
              the one that has waited longest.
            </>
          }
        />
        <Reveal className="w-full max-w-[880px] min-w-0">
          <ToastStack />
        </Reveal>
      </Wrap>
    </Section>
  );
}
