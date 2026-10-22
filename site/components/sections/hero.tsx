import { Fragment } from "react";
import { Handoff } from "@/components/install/handoff";
import "@/components/hero/hero.css";
import { WindowDemo } from "@/components/window-demo";
import { Arrow } from "@/components/ui/arrow";
import { ButtonLink } from "@/components/ui/button";
import { CopyCommand } from "@/components/ui/copy-command";
import { LitMark, Wrap } from "@/components/ui/frame";
import { Reveal, RiseLines } from "@/components/ui/rise";
import { PorchDot } from "@/components/ui/wordmark";
import { INSTALL } from "@/lib/sections";

// The hero (DESIGN.md, "Hero"): what kennel does, the four marks the page
// speaks in, how to get it, and a live window of the app you can use.
export function Hero() {
  return (
    <section id="top" className="relative overflow-x-clip pt-[clamp(4rem,9vw,7.5rem)] pb-[clamp(4rem,8vw,7rem)]">
      <Wrap className="relative">
        <p className="kh-in t-label flex items-start gap-2.5">
          <span className="flex h-[1.4em] items-center">
            <LitMark lit size={8} />
          </span>
          <span className="text-ash">free and open source</span>
        </p>

        <div className="mt-7">
          <RiseLines
            as="h1"
            now
            delay={80}
            className="t-hero text-chalk"
            lines={[
              "Know what",
              "every agent did,",
              <Fragment key="3">
                and take it back
                <PorchDot delay={1100} />
              </Fragment>,
            ]}
          />
        </div>

        <div className="mt-10 grid grid-cols-1 gap-8 lg:grid-cols-[minmax(0,1fr)_520px] lg:items-end lg:gap-12">
          <p className="kh-in t-lede max-w-[40ch]" style={{ "--d": "380ms" } as React.CSSProperties}>
            Every coding agent you run, in one native window. Undo what they break, and pick up any session
            where it left off.
          </p>
          {/* A phone can't install a desktop app, so it gets a way to send
              itself the link instead of a command it can't run. */}
          <div className="kh-in hidden pointer-coarse:block" style={{ "--d": "460ms" } as React.CSSProperties}>
            <Handoff />
          </div>
          <div className="kh-in pointer-coarse:hidden" style={{ "--d": "460ms" } as React.CSSProperties}>
            <CopyCommand command={INSTALL} wrap label="copy the install command" className="max-sm:text-[12px]" />
            <div className="mt-2 flex flex-wrap items-center justify-between gap-x-4">
              <p className="t-small text-smoke">Linux. macOS and Windows in testing.</p>
              <ButtonLink href="#install" kind="quiet" className="-mx-1">
                <span className="inline-flex items-center gap-1.5">
                  other ways to install
                  <span className="kh-down">
                    <Arrow dir="down" className="size-3.5" />
                  </span>
                </span>
              </ButtonLink>
            </div>
          </div>
        </div>

        <Reveal className="mt-14 lg:mt-16" delay={200}>
          <WindowDemo />
        </Reveal>
      </Wrap>
    </section>
  );
}
