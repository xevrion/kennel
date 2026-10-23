import { Fragment } from "react";
import { Handoff } from "@/components/install/handoff";
import "@/components/hero/hero.css";
import { Silk } from "@/components/hero/silk";
import { WindowDemo } from "@/components/window-demo";
import { CopyCommand } from "@/components/ui/copy-command";
import { Wrap } from "@/components/ui/frame";
import { Reveal, RiseLines } from "@/components/ui/rise";
import { PorchDot } from "@/components/ui/wordmark";
import { INSTALL } from "@/lib/sections";

// The hero: what kennel does, how to get it, and a live window of the app
// you can use, centred over the "kennel" silk shader.
export function Hero() {
  return (
    <section id="top" className="relative overflow-x-clip pt-[clamp(4rem,8vw,6.5rem)] pb-[clamp(3rem,6vw,5rem)]">
      {/* The shader fills the top of the page and fades out before the
          window, so the demo sits on plain black. */}
      {/* It starts under the nav (-3.5rem), and a soft dark pool sits behind
          the words so they read wherever the light is. */}
      <div
        aria-hidden
        className="absolute inset-x-0 -top-14 -z-10 h-[min(900px,105svh)] opacity-75"
        style={{ maskImage: "linear-gradient(to bottom, black 50%, transparent)" }}
      >
        <Silk />
        <div className="absolute inset-0 bg-[radial-gradient(ellipse_45%_42%_at_50%_52%,color-mix(in_oklab,var(--background)_60%,transparent),transparent)]" />
      </div>
      <Wrap className="relative flex flex-col items-center text-center">
        <RiseLines
          as="h1"
          now
          delay={80}
          className="t-hero text-chalk"
          lines={[
            "Know what every agent did,",
            <Fragment key="2">
              and take it back
              <PorchDot halo={false} delay={1100} />
            </Fragment>,
          ]}
        />

        <p className="kh-in t-lede mt-5 max-w-[42ch]" style={{ "--d": "380ms" } as React.CSSProperties}>
          Every coding agent you run, in one native window. Undo what they break, and pick up any session
          where it left off.
        </p>

        {/* A phone can't install a desktop app, so it gets a way to send
            itself the link instead of a command it can't run. */}
        <div className="kh-in mt-8 hidden w-full max-w-[520px] pointer-coarse:block" style={{ "--d": "460ms" } as React.CSSProperties}>
          <Handoff />
        </div>
        <div className="kh-in mt-8 w-full max-w-[520px] pointer-coarse:hidden" style={{ "--d": "460ms" } as React.CSSProperties}>
          <CopyCommand command={INSTALL} wrap label="copy the install command" className="text-left max-sm:text-[12px]" />
          <p className="t-small mt-2.5 text-[13px] text-smoke">Linux. macOS and Windows in testing.</p>
        </div>

        <Reveal className="mt-14 w-full text-left" delay={200}>
          <WindowDemo />
        </Reveal>
      </Wrap>
    </section>
  );
}
