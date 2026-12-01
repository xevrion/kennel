"use client";

import { AnimatePresence, motion, MotionConfig } from "motion/react";
import { DownloadNote, DownloadRow, useOs } from "@/components/download/download";
import { CopyIcon, useCopy } from "@/components/ui/copy-command";
import { INSTALL, INSTALL_WINDOWS } from "@/lib/sections";

// The hero's way in: the download row (the pill for your system, the
// other two, GitHub), and under it the install line as a quiet pill you
// click to copy, for your system's terminal. No box, no border: the pills
// sit on the shader by tone alone. Copying grows a "Copied" tag out of the
// copy chip on a spring.

const SPRING = { type: "spring", bounce: 0.3, duration: 0.45 } as const;

export function HeroCta() {
  return (
    <div className="flex flex-col items-center">
      <DownloadRow />
      <InstallLine />
      <Caption />
    </div>
  );
}

// Under the install line. On macOS and Windows it also says what the
// download needs, since neither build is signed yet, in one line.
function Caption() {
  const os = useOs();
  const className = "mt-3 max-w-[30rem] text-balance text-[13px] text-chalk/80";
  if (os === "macos" || os === "windows") return <DownloadNote brief className={className} />;
  return <p className={className}>Or paste that in a terminal. Free and MIT licensed.</p>;
}

function InstallLine() {
  // Windows gets its own line; the server renders the one Linux and macOS
  // share.
  const windows = useOs() === "windows";
  const command = windows ? INSTALL_WINDOWS : INSTALL;
  const [copied, copy] = useCopy(command);
  return (
    <MotionConfig transition={SPRING} reducedMotion="user">
      <motion.button
        layout
        type="button"
        onClick={copy}
        whileTap={{ scale: 0.98 }}
        aria-label="Copy the install command"
        style={{ borderRadius: 999 }}
        className="group mt-6 flex h-10 max-w-full items-center gap-3 bg-background/55 pr-1.5 pl-4 text-[13px] shadow-[inset_0_0_0_1px_var(--rule)] backdrop-blur-md transition-colors duration-(--dur-hover) hover:bg-background/75 max-sm:text-[11.5px]"
      >
        <motion.span layout="position" aria-hidden className="font-mono text-ash select-none">
          {windows ? ">" : "$"}
        </motion.span>
        <motion.code
          layout="position"
          className="min-w-0 truncate font-mono text-ash transition-colors duration-(--dur-hover) group-hover:text-chalk"
        >
          {command}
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
