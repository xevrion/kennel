import { Handoff } from "@/components/install/handoff";
import { Homecoming } from "@/components/install/homecoming";
import { InstallTabs } from "@/components/install/install-tabs";
import { Band, BandHead, BandNote } from "@/components/ui/band";
import { Section } from "@/components/ui/frame";
import { REPO, SECTIONS } from "@/lib/sections";

// 09 Install: the band that waits on you. The doghouse with the agents
// going in, and the install box under it.
export function Install() {
  return (
    <Section {...SECTIONS.install}>
      <Band
        glow="install"
        side={
          <>
            <BandHead title={["Bring your", "agents home."]} lede="Free and MIT licensed. Needs claude or codex on your PATH." />
            {/* On a phone the first thing here is sending the link to a
                computer; the install box says what that computer needs. */}
            <Handoff className="px-6 pb-6 sm:px-10" />
            <BandNote
              title="The guide"
              text={
                <>
                  Every key and setting, in{" "}
                  <a
                    className="text-ash underline decoration-rule-hi underline-offset-4 transition-colors duration-(--dur-hover) hover:text-chalk hover:decoration-ash"
                    href={`${REPO}/blob/main/desktop/README.md`}
                  >
                    the README
                  </a>
                  .
                </>
              }
            />
          </>
        }
        art={
          <div className="flex w-full flex-col items-center gap-6 xl:flex-row xl:gap-6">
            <Homecoming className="h-auto w-full max-w-[340px] shrink-0 select-none xl:w-[240px]" />
            <div className="w-full min-w-0">
              <InstallTabs />
            </div>
          </div>
        }
      />
    </Section>
  );
}
