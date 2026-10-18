"use client";

import { useState } from "react";
import { CopyCommand } from "./copy-command";

const SYSTEMS = ["Linux", "macOS", "Windows"] as const;
type System = (typeof SYSTEMS)[number];

const REPO = "https://github.com/xevrion/kennel";

export function InstallTabs() {
  const [system, setSystem] = useState<System>("Linux");
  const index = SYSTEMS.indexOf(system);

  return (
    <div className="mx-auto w-full max-w-[640px]">
      <div
        role="tablist"
        aria-label="your system"
        className="relative mx-auto grid w-fit grid-cols-3 rounded-[11px] bg-mantle p-1 shadow-[0_0_0_1px_var(--color-line)]"
      >
        <span
          aria-hidden
          className="absolute top-1 bottom-1 left-1 w-[calc((100%-8px)/3)] rounded-[7px] bg-raised shadow-[0_0_0_1px_var(--color-line-strong)] transition-transform duration-300 ease-(--ease-out)"
          style={{ transform: `translateX(${index * 100}%)` }}
        />
        {SYSTEMS.map((s) => (
          <button
            key={s}
            type="button"
            role="tab"
            aria-selected={s === system}
            onClick={() => setSystem(s)}
            className={`relative z-10 h-8 px-5 text-[13px] transition-colors duration-150 ${
              s === system ? "text-fg" : "text-subtle hover:text-muted"
            }`}
          >
            {s}
          </button>
        ))}
      </div>

      <div className="mt-6 min-h-[188px]" role="tabpanel">
        {system === "Linux" ? (
          <div className="space-y-3">
            <CopyCommand command={`git clone ${REPO} && kennel/desktop/packaging/install.sh`} />
            <p className="text-center text-[13.5px] leading-relaxed text-subtle">
              Builds kennel and installs it for your user, with an icon and a menu entry. No sudo.
              Needs Rust and a few system libraries, listed in the{" "}
              <a className="text-muted underline decoration-line-strong underline-offset-4 hover:text-fg" href={`${REPO}/blob/main/CONTRIBUTING.md#building`}>
                guide
              </a>
              . Packages for Debian, Ubuntu, Fedora, openSUSE and Arch come with the first release.
            </p>
          </div>
        ) : (
          <div className="rounded-xl bg-mantle px-5 py-6 text-center shadow-[0_0_0_1px_var(--color-line)]">
            <p className="text-[14px] text-fg">kennel for {system} is in testing.</p>
            <p className="mx-auto mt-2 max-w-[44ch] text-[13.5px] leading-relaxed text-subtle">
              {system === "Windows"
                ? "The first test builds are being tried on real PCs now."
                : "The code for the Mac is written and is being tested next."}{" "}
              Watch the repo, and it lands with a one-line install.
            </p>
            <a
              href={`${REPO}/releases`}
              className="press mt-4 inline-flex h-9 items-center rounded-lg bg-raised px-4 text-[13px] text-fg shadow-[0_0_0_1px_var(--color-line-strong)] transition-colors duration-150 hover:bg-raised-hover"
            >
              Watch releases
            </a>
          </div>
        )}
      </div>
    </div>
  );
}
