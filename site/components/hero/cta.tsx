"use client";

import { AnimatePresence, motion, MotionConfig } from "motion/react";
import { Arrow, GitHubMark } from "@/components/ui/arrow";
import { CopyIcon, useCopy } from "@/components/ui/copy-command";
import { INSTALL, REPO } from "@/lib/sections";

// The hero's way in: two pills (get kennel, GitHub) and under them the
// install line as a quiet pill you click to copy. No box, no border: the
// pills sit on the shader by tone alone. Copying grows a "Copied" tag out
// of the copy chip on a spring.

const PILL =
  "press group/btn inline-flex h-11 items-center gap-2 rounded-full text-[15px] font-medium tracking-[-0.005em] whitespace-nowrap";
const SPRING = { type: "spring", bounce: 0.3, duration: 0.45 } as const;

export function HeroCta() {
  return (
    <div className="flex flex-col items-center">
      <div className="flex flex-wrap items-center justify-center gap-2.5">
        <a
          href="#install"
          className={`${PILL} bg-primary pr-4 pl-5 text-primary-foreground shadow-[inset_0_1px_0_rgb(255_255_255/0.3),0_1px_2px_rgb(0_0_0/0.25),0_10px_30px_-10px_color-mix(in_oklab,var(--foreground)_45%,transparent)] hover:opacity-90`}
        >
          Get kennel
          <span className="btn-trail inline-flex">
            <Arrow dir="down" className="size-3.5" />
          </span>
        </a>
        <a
          href={REPO}
          className={`${PILL} bg-foreground/[0.07] px-4 text-chalk backdrop-blur-md hover:bg-foreground/[0.12]`}
        >
          <GitHubMark className="size-[17px]" />
          GitHub
        </a>
      </div>
      <InstallLine />
      <p className="mt-3 text-[13px] text-chalk/80">Linux. macOS and Windows in testing.</p>
    </div>
  );
}

function InstallLine() {
  const [copied, copy] = useCopy(INSTALL);
  return (
    <MotionConfig transition={SPRING} reducedMotion="user">
      <motion.button
        layout
        type="button"
        onClick={copy}
        whileTap={{ scale: 0.98 }}
        aria-label="copy the install command"
        style={{ borderRadius: 999 }}
        className="group mt-6 flex h-10 max-w-full items-center gap-3 bg-background/55 pr-1.5 pl-4 text-[13px] shadow-[inset_0_0_0_1px_var(--rule)] backdrop-blur-md transition-colors duration-(--dur-hover) hover:bg-background/75 max-sm:text-[11.5px]"
      >
        <motion.span layout="position" aria-hidden className="font-mono text-ash select-none">
          $
        </motion.span>
        <motion.code
          layout="position"
          className="min-w-0 truncate font-mono text-ash transition-colors duration-(--dur-hover) group-hover:text-chalk"
        >
          {INSTALL}
        </motion.code>
        <motion.span
          layout
          style={{ borderRadius: 999 }}
          className={`flex h-7 flex-none items-center transition-colors duration-200 ${
            copied ? "bg-primary text-primary-foreground" : "bg-foreground/[0.07] text-ash group-hover:text-chalk"
          }`}
        >
          <motion.span layout="position" className="relative size-7 flex-none">
            <CopyIcon copied={copied} className="size-3.5" check="text-primary-foreground" />
          </motion.span>
          <AnimatePresence initial={false} mode="popLayout">
            {copied && (
              <motion.span
                key="copied"
                initial={{ opacity: 0, filter: "blur(4px)" }}
                animate={{ opacity: 1, filter: "blur(0px)" }}
                exit={{ opacity: 0, filter: "blur(4px)" }}
                className="-ml-1 pr-3 font-sans text-[12.5px] font-medium"
              >
                Copied
              </motion.span>
            )}
          </AnimatePresence>
        </motion.span>
      </motion.button>
      <span className="sr-only" aria-live="polite">
        {copied ? "copied to the clipboard" : ""}
      </span>
    </MotionConfig>
  );
}
