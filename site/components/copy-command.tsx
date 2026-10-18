"use client";

import { useEffect, useRef, useState } from "react";
import { Check, Copy } from "lucide-react";

export function CopyCommand({ command, label }: { command: string; label?: string }) {
  const [copied, setCopied] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(command);
    } catch {
      return;
    }
    setCopied(true);
    clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setCopied(false), 1600);
  };

  return (
    <div className="flex min-w-0 items-center gap-2 rounded-xl bg-mantle py-1.5 pr-1.5 pl-4 shadow-[0_0_0_1px_var(--color-line-strong)]">
      <span className="font-mono text-[13px] text-subtle select-none" aria-hidden>
        $
      </span>
      <code className="min-w-0 flex-1 overflow-x-auto font-mono text-[13px] whitespace-nowrap text-fg [scrollbar-width:none]">
        {command}
      </code>
      <button
        type="button"
        onClick={copy}
        aria-label={copied ? "copied" : (label ?? "copy command")}
        className="press relative grid size-9 flex-none place-items-center rounded-lg text-muted transition-colors duration-150 hover:bg-raised hover:text-fg"
      >
        {/* Both icons stay mounted and cross-fade, so the swap has an exit too. */}
        <Copy
          className="col-start-1 row-start-1 size-4 transition-[opacity,scale,filter] duration-200 ease-[cubic-bezier(0.2,0,0,1)]"
          strokeWidth={1.75}
          style={{ opacity: copied ? 0 : 1, scale: copied ? 0.25 : 1, filter: copied ? "blur(4px)" : "none" }}
          aria-hidden
        />
        <Check
          className="col-start-1 row-start-1 size-4 text-ok transition-[opacity,scale,filter] duration-200 ease-[cubic-bezier(0.2,0,0,1)]"
          strokeWidth={2}
          style={{ opacity: copied ? 1 : 0, scale: copied ? 1 : 0.25, filter: copied ? "none" : "blur(4px)" }}
          aria-hidden
        />
      </button>
    </div>
  );
}
