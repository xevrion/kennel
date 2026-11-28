import { DownloadNote, DownloadRow } from "@/components/download/download";
import { Handoff } from "@/components/install/handoff";
import { Section } from "@/components/ui/frame";
import { Reveal } from "@/components/ui/rise";
import { PorchDot } from "@/components/ui/wordmark";
import { RAILS_WIDE } from "@/lib/rails";
import { SECTIONS } from "@/lib/sections";

// 12 The last word before the footer: the page's second and last porch
// dot (BRAND.md), the download for your system and a star on GitHub. On a
// phone, the handoff instead, as in the hero.
export function GetKennel() {
  return (
    <Section {...SECTIONS.get}>
      <div className={`${RAILS_WIDE} relative overflow-hidden`}>
        <div
          aria-hidden
          className="absolute inset-0 -z-10 bg-[radial-gradient(ellipse_55%_70%_at_50%_100%,color-mix(in_oklab,var(--foreground)_7%,transparent),transparent)]"
        />
        <Reveal className="flex flex-col items-center px-6 pt-[clamp(4rem,9vw,7rem)] pb-[clamp(4rem,8vw,6.5rem)] text-center sm:px-10">
          <h2 className="t-hero max-w-[18ch] text-[clamp(2.25rem,1.4rem+3.4vw,4rem)] text-balance text-chalk">
            Every agent, back where you left it
            <PorchDot delay={500} />
          </h2>
          <p className="t-lede mt-4 max-w-[40ch] text-pretty">
            Free and open source, for Linux, macOS and Windows. kennel itself opens no network connections.
          </p>
          <div className="mt-9 w-full pointer-coarse:hidden">
            <DownloadRow github="Star on GitHub" />
            <DownloadNote className="t-small mx-auto mt-4 max-w-[34rem] text-balance text-smoke" />
          </div>
          <Handoff className="mt-8 w-full max-w-[520px] text-left" />
        </Reveal>
      </div>
    </Section>
  );
}
