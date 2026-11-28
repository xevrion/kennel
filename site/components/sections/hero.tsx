import { Fragment } from "react";
import { Handoff } from "@/components/install/handoff";
import { HeroCta } from "@/components/hero/cta";
import "@/components/hero/hero.css";
import { Silk } from "@/components/hero/silk";
import { WindowDemo } from "@/components/window-demo";
import { Wrap } from "@/components/ui/frame";
import { Reveal, RiseLines } from "@/components/ui/rise";
import { PorchDot } from "@/components/ui/wordmark";

// The hero: what kennel does, how to get it, and a live window of the app
// you can use, centred over the "kennel" silk shader.
export function Hero() {
  return (
    <section id="top" className="relative overflow-x-clip pt-[clamp(4rem,8vw,6.5rem)] pb-[clamp(3rem,6vw,5rem)] lg:pt-[clamp(3rem,14svh-3.5rem,6.5rem)]">
      {/* The shader fills the top of the page and fades out before the
          window, so the demo sits on plain black. */}
      {/* It starts under the nav (-3.5rem), and a soft dark pool sits behind
          the words so they read wherever the light is. */}
      {/* The shader draws its own fade and strength (alpha), so only the
          still pool is masked and the moving layer is composited as is. */}
      <div aria-hidden className="absolute inset-x-0 -top-14 -z-10 h-[min(900px,105svh)]">
        <Silk alpha={0.75} />
        <div
          className="absolute inset-0 bg-[radial-gradient(ellipse_45%_42%_at_50%_52%,color-mix(in_oklab,var(--background)_60%,transparent),transparent)] opacity-75"
          style={{ maskImage: "linear-gradient(to bottom, black 50%, transparent)" }}
        />
      </div>
      {/* On a laptop the space above the headline and around the buttons
          follows the screen's height, so the headline, the way in and the
          top of the window read as one first screen at 800 px tall, and a
          taller screen gets the full room. */}
      <Wrap className="relative flex flex-col items-center text-center">
        <RiseLines
          as="h1"
          now
          delay={80}
          className="t-hero text-chalk"
          lines={[
            "Every coding agent, one window.",
            <Fragment key="2">
              Close it, they come back
              <PorchDot halo={false} delay={1100} />
            </Fragment>,
          ]}
        />

        <p className="kh-in kh-lede t-lede mt-5 max-w-[42ch]" style={{ "--d": "380ms" } as React.CSSProperties}>
          kennel keeps your claude and codex sessions as native tabs that survive a restart, and can undo
          what an agent did.
        </p>

        {/* A phone can't install a desktop app, so it gets a way to send
            itself the link instead of a command it can't run. */}
        <div className="kh-in mt-8 hidden w-full max-w-[520px] pointer-coarse:block" style={{ "--d": "460ms" } as React.CSSProperties}>
          <Handoff />
        </div>
        <div className="kh-in mt-9 w-full pointer-coarse:hidden lg:mt-[clamp(1.75rem,5svh-0.5rem,2.25rem)]" style={{ "--d": "460ms" } as React.CSSProperties}>
          <HeroCta />
        </div>

        <Reveal className="mt-14 w-full text-left lg:mt-[clamp(2.25rem,8svh-1.75rem,3.5rem)]" delay={200}>
          <WindowDemo />
        </Reveal>
      </Wrap>
    </section>
  );
}
