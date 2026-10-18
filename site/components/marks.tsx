// The same marks the app draws (desktop/src/ui/marks.rs and assets/icons),
// so the page and the app read alike.

export type Status = "working" | "waiting" | "running" | "asleep";
export type Agent = "claude" | "codex" | "shell";

export const statusLabel: Record<Status, string> = {
  working: "working",
  waiting: "waiting on you",
  running: "running",
  asleep: "asleep",
};

export function StatusMark({ status }: { status: Status }) {
  return (
    <span
      className="relative flex size-2.5 flex-none items-center justify-center"
      role="img"
      aria-label={statusLabel[status]}
    >
      {status === "working" && (
        <svg viewBox="0 0 10 10" className="spin size-2.5 text-working" fill="none">
          <path
            d="M5 .75A4.25 4.25 0 1 1 .75 5"
            stroke="currentColor"
            strokeWidth="1.5"
            strokeLinecap="round"
          />
        </svg>
      )}
      {status === "running" && <span className="size-1.5 rounded-full bg-ok" />}
      {status === "waiting" && (
        <span className="flex size-2.5 items-center justify-center rounded-full border-[1.5px] border-warn">
          <span className="size-1 rounded-full bg-warn" />
        </span>
      )}
      {status === "asleep" && (
        <span className="size-2 rounded-full border-[1.5px] border-subtle/70" />
      )}
    </span>
  );
}

export function AgentGlyph({ agent, className = "" }: { agent: Agent; className?: string }) {
  const common = {
    viewBox: "0 0 14 14",
    fill: "none",
    stroke: "currentColor",
    strokeWidth: 1.5,
    className: `size-3.5 flex-none ${className}`,
    "aria-hidden": true,
  } as const;
  if (agent === "claude")
    return (
      <svg {...common} strokeLinecap="round">
        <path d="M7 1.5v11M2.24 4.25l9.52 5.5M2.24 9.75l9.52-5.5" />
      </svg>
    );
  if (agent === "codex")
    return (
      <svg {...common} strokeLinejoin="round">
        <path d="M7 1.75 12.25 7 7 12.25 1.75 7z" />
      </svg>
    );
  return (
    <svg {...common} strokeLinecap="round">
      <path d="M7 1.25v11.5M9.75 4.1C9.5 3.2 8.4 2.75 7 2.75c-1.6 0-2.75.75-2.75 2S5.4 6.5 7 7s2.75 1 2.75 2.25S8.6 11.25 7 11.25c-1.45 0-2.55-.5-2.8-1.4" />
    </svg>
  );
}

export function Key({ children }: { children: React.ReactNode }) {
  return (
    <kbd className="inline-flex h-5 min-w-5 items-center justify-center rounded-[5px] border border-line-strong bg-raised px-1.5 font-mono text-[11px] leading-none text-muted">
      {children}
    </kbd>
  );
}

export function Keys({ keys }: { keys: string }) {
  return (
    <span className="inline-flex items-center gap-1">
      {keys.split("+").map((k) => (
        <Key key={k}>{k}</Key>
      ))}
    </span>
  );
}
