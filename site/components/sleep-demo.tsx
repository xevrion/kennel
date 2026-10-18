"use client";

import { useState } from "react";
import { Keys, StatusMark, type Status } from "./marks";

type T = { name: string; mb: number; status: Status };

const START: T[] = [
  { name: "fix login 500", mb: 312, status: "working" },
  { name: "hero copy", mb: 288, status: "waiting" },
  { name: "rate limiter", mb: 268, status: "running" },
  { name: "dark mode", mb: 295, status: "running" },
  { name: "release notes", mb: 241, status: "running" },
  { name: "move auth", mb: 276, status: "running" },
  { name: "dotfiles", mb: 6, status: "running" },
];

export function SleepDemo() {
  const [tabs, setTabs] = useState(START);
  const asleep = tabs.some((t) => t.status === "asleep");
  const used = tabs.reduce((n, t) => n + (t.status === "asleep" ? 0 : t.mb), 0);
  const freed = START.reduce((n, t) => n + t.mb, 0) - used;

  const toggle = () =>
    setTabs(
      asleep
        ? START
        : (ts) =>
            // Never a tab that is working or waiting on you.
            ts.map((t) => (t.status === "running" ? { ...t, status: "asleep" } : t)),
    );

  return (
    <div className="rounded-[14px] bg-base p-2 shadow-[0_0_0_1px_rgb(205_214_244/0.1),0_16px_48px_-20px_rgb(0_0_0/0.7)]">
      <ul>
        {tabs.map((t) => (
          <li key={t.name} className="flex h-9 items-center gap-2.5 rounded-lg px-2.5">
            <StatusMark status={t.status} />
            <span
              className={`flex-1 truncate text-[13px] transition-colors duration-200 ${
                t.status === "asleep" ? "text-subtle" : "text-fg"
              }`}
            >
              {t.name}
            </span>
            <span
              className="font-mono text-[11.5px] tabular-nums text-subtle transition-[opacity,filter] duration-200"
              style={{
                opacity: t.status === "asleep" ? 0 : 1,
                filter: t.status === "asleep" ? "blur(2px)" : "none",
              }}
            >
              {t.mb} MB
            </span>
          </li>
        ))}
      </ul>
      <div className="mt-2 flex items-center gap-3 rounded-[10px] bg-mantle px-3 py-2.5">
        <div className="min-w-0 flex-1">
          <p className="font-mono text-[15px] font-medium tabular-nums">
            {(used / 1000).toFixed(2)} GB
            <span className="ml-2 text-[12px] font-normal text-subtle">in use</span>
          </p>
          <p className="text-[12px] text-subtle" aria-live="polite">
            {asleep ? `${(freed / 1000).toFixed(2)} GB freed, two tabs kept awake` : "all seven awake"}
          </p>
        </div>
        <button
          type="button"
          onClick={toggle}
          className="press flex h-9 flex-none items-center gap-2 rounded-lg bg-raised px-3 text-[13px] text-fg shadow-[0_0_0_1px_var(--color-line-strong)] transition-colors duration-150 hover:bg-[#2a2a3d]"
        >
          {asleep ? "wake them" : "sleep idle tabs"}
          {!asleep && (
            <span className="hidden sm:inline-flex">
              <Keys keys="alt+shift+z" />
            </span>
          )}
        </button>
      </div>
    </div>
  );
}
