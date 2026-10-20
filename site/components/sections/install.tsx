import { Fragment } from "react";
import { Handoff } from "@/components/install/handoff";
import { InstallTabs } from "@/components/install/install-tabs";
import { Arrow } from "@/components/ui/arrow";
import { ButtonLink } from "@/components/ui/button";
import { Section, Wrap } from "@/components/ui/frame";
import { RiseLines } from "@/components/ui/rise";
import { PorchDot } from "@/components/ui/wordmark";
import { REPO, SECTIONS } from "@/lib/sections";

// 10 Install: the one section waiting on you, so the one with the
// porchlight mark, and the page's last porch dot.
export function Install() {
  return (
    <Section {...SECTIONS.install} waiting className="pb-[clamp(5rem,9vw,8.5rem)]">
      <Wrap className="pt-[clamp(3rem,6vw,5.5rem)]">
        <div className="mx-auto max-w-[760px] text-center">
          <RiseLines
            as="h2"
            className="t-h2 text-chalk"
            lines={[
              <Fragment key="1">
                Bring your agents home
                <PorchDot delay={700} />
              </Fragment>,
            ]}
          />
          <p className="t-lede mx-auto mt-5 max-w-[46ch] text-balance">
            Free and MIT licensed. You need claude or codex on your PATH for agent tabs.
          </p>
        </div>
        {/* On a phone the first thing here is sending the link to a
            computer; the install box under it says what that computer needs. */}
        <Handoff className="mx-auto mt-10 max-w-[640px]" />
        <div className="mt-12 pointer-coarse:mt-8">
          <InstallTabs />
        </div>
        <div className="mt-8 flex justify-center">
          <ButtonLink href={`${REPO}/blob/main/desktop/README.md`} trail={<Arrow dir="up-right" className="size-3.5" />}>
            read the guide
          </ButtonLink>
        </div>
      </Wrap>
    </Section>
  );
}
