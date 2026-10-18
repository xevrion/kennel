"use client";

import { AgentGlyph, StatusMark, type Agent, type Status } from "@/components/ui/marks";
import { s } from "./styles";

// The inside of the restart demo's window: kennel's sidebar of six tabs and
// the pane of the one you were on. Drawn in the app's own colors and type.

export type Tab = { name: string; agent: Agent; status: Status; mb: number; path: string };

export const TABS: Tab[] = [
  { name: "fix login 500", agent: "claude", status: "working", mb: 312, path: "~/Coding/api" },
  { name: "rate limiter", agent: "codex", status: "running", mb: 268, path: "~/Coding/api" },
  { name: "dev server", agent: "shell", status: "running", mb: 288, path: "~/Coding/site" },
  { name: "dark mode", agent: "claude", status: "asleep", mb: 0, path: "~/Coding/site" },
  { name: "release notes", agent: "codex", status: "asleep", mb: 0, path: "~/Coding/kennel" },
  { name: "dotfiles", agent: "shell", status: "asleep", mb: 0, path: "~/.dotfiles" },
];
export const ACTIVE = 0;
export const SESSION = "0f4f834e";
export const RESUME = "claude --resume 0f4f834e-19a3-4c2e-…";

// The last lines the tab had on screen, which come back after the resume.
type Line = { glyph?: string; glyphClass?: string; text: string; dim?: boolean; indent?: boolean };
export const LINES: Line[] = [
  { glyph: ">", text: "the login page 500s when the cookie is stale", dim: true },
  { glyph: "●", glyphClass: "text-app-muted", text: "Read src/auth/session.rs" },
  { glyph: "●", glyphClass: "text-app-muted", text: "Update src/auth/session.rs" },
  { glyph: "⎿", text: "a stale cookie now signs you out", dim: true, indent: true },
  { glyph: "●", glyphClass: "text-app-muted", text: "Bash cargo test auth" },
  { glyph: "⎿", text: "14 passed", dim: true, indent: true },
  { glyph: "✻", glyphClass: "text-lamp", text: "Writing a test for an expired cookie…" },
];

export type Pane = {
  /** The pane header's status. */
  status: Status;
  word: string;
  /** Characters of the resume command typed so far; -1 when there is no resume line. */
  typed: number;
  /** How many of the old lines are back. */
  lines: number;
};

export function RestartApp({ tabs, pane, waking }: { tabs: Tab[]; pane: Pane; waking: boolean }) {
  const awake = tabs.filter((t) => t.status !== "asleep");
  const mb = awake.reduce((n, t) => n + t.mb, 0);
  const active = tabs[ACTIVE];
  return (
    <div className={`${s.app} font-term`}>
      <aside className={`${s.side} bg-app-side`}>
        <div className="flex h-9 items-center justify-between border-b border-app-line px-3 text-[11.5px]">
          <span className="font-semibold text-app-fg">kennel</span>
          <span className="text-app-muted tabular-nums">
            {awake.length}/{tabs.length}
          </span>
        </div>
        <ul className="flex-1 space-y-px p-1.5">
          {tabs.map((t, i) => (
            <li
              key={t.name}
              className={`flex h-[29px] items-center gap-2 rounded-[6px] px-2 text-[11.5px] ${
                i === ACTIVE ? "bg-white/[0.06]" : ""
              }`}
            >
              <Mark status={t.status} animate={waking} />
              <span
                className={`min-w-0 flex-1 truncate transition-colors duration-(--dur-wake) ${
                  t.status === "asleep" ? "text-app-muted/70" : "text-app-fg"
                }`}
              >
                {t.name}
              </span>
              <span className="plug-glyph">
                <AgentGlyph agent={t.agent} className="size-3 text-app-muted/60" />
              </span>
            </li>
          ))}
        </ul>
        <div className="flex h-8 items-center border-t border-app-line px-3 text-[10.5px] text-app-muted tabular-nums">
          {awake.length} awake · {mb} MB
        </div>
      </aside>
      <div className="flex min-w-0 flex-1 flex-col">
        <div className="flex h-9 flex-none items-center gap-2 border-b border-app-line px-3.5 text-[11.5px]">
          <span className="truncate font-semibold text-app-fg">{active.name}</span>
          <span className={`${s.path} truncate text-app-muted`}>{active.path}</span>
          <span className="ml-auto flex flex-none items-center gap-1.5 text-app-muted">
            <Mark status={pane.status} animate={waking} />
            <span>{pane.word}</span>
          </span>
        </div>
        <div className="min-h-0 flex-1 overflow-hidden px-3.5 py-3 text-[11px] leading-[1.65]">
          {pane.typed >= 0 && (
            <p className="mb-2 break-all whitespace-pre-wrap text-app-fg">
              <span className="text-app-muted">$ </span>
              {RESUME.slice(0, pane.typed)}
              {pane.typed < RESUME.length && <span className={s.cursor} aria-hidden />}
            </p>
          )}
          {LINES.slice(0, pane.lines).map((l, i) => (
            <p
              key={i}
              className={`flex gap-2 truncate ${l.indent ? "pl-3" : ""} ${pane.typed >= 0 ? s.lineIn : ""}`}
            >
              {l.glyph && <span className={`flex-none ${l.glyphClass ?? "text-app-muted"}`}>{l.glyph}</span>}
              <span className={`truncate ${l.dim ? "text-app-muted" : "text-app-fg"}`}>{l.text}</span>
            </p>
          ))}
        </div>
      </div>
    </div>
  );
}

// A status mark that wakes (scale 0.2 to 1 with opacity, 220 ms) when it
// changes during the boot, and simply sits there otherwise.
function Mark({ status, animate }: { status: Status; animate: boolean }) {
  return (
    <span key={status} className={`inline-flex ${animate ? s.markIn : ""}`}>
      <StatusMark status={status} label={false} />
    </span>
  );
}
