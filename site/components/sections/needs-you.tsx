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
              <p>
                <b>Claude and Codex report when they start, finish or need an answer</b>, and kennel
                shows it on every tab. No guessing from the screen, no hooks.
              </p>
              <p>
                <Keys keys="alt+u" /> jumps to the tab that has waited on you longest. A notification
                and the tray tell you when one needs you, and the inbox keeps what you missed.
              </p>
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
