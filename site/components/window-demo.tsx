"use client";

import { useEffect, useRef, useState } from "react";
import {
  ChevronDown,
  Folder,
  FolderPlus,
  GitBranch,
  PanelLeft,
  Plus,
  Power,
  Search,
  Settings,
} from "lucide-react";
import { AgentGlyph, Keys, StatusMark, type Agent, type Status } from "./marks";

type Line = { k: "you" | "agent" | "tool" | "out" | "dim" | "prompt"; t: string };

type Tab = {
  id: string;
  name: string;
  folder: string;
  path: string;
  agent: Agent;
  status: Status;
  mb: number;
  session?: string;
  lines: Line[];
};

const TABS: Tab[] = [
  {
    id: "login",
    name: "fix login 500",
    folder: "api",
    path: "~/Coding/api",
    agent: "claude",
    status: "working",
    mb: 312,
    session: "4b1e9a07-2c5d-4f1e-9a3b-7d0c2e8f6a14",
    lines: [
      { k: "you", t: "login returns 500 when the email has a plus sign in it" },
      { k: "agent", t: "I'll check how the email is parsed before the lookup." },
      { k: "tool", t: "Read(src/auth/login.rs)" },
      { k: "out", t: "Read 84 lines" },
      { k: "agent", t: 'The email is URL-decoded twice, so "+" turns into a space.' },
      { k: "tool", t: "Update(src/auth/login.rs)" },
      { k: "out", t: "Updated 2 lines, removed 1" },
      { k: "dim", t: "✻ Running the tests… (esc to interrupt)" },
    ],
  },
  {
    id: "limiter",
    name: "rate limiter",
    folder: "api",
    path: "~/Coding/api",
    agent: "codex",
    status: "asleep",
    mb: 268,
    session: "019a3c2e-77b1-7d40-9f12-5c1d0e8a4b3f",
    lines: [
      { k: "you", t: "add a token bucket limiter to the public routes" },
      { k: "agent", t: "Added RateLimit middleware: 60 requests a minute per key." },
      { k: "out", t: "src/middleware/rate_limit.rs (new)" },
      { k: "out", t: "src/routes.rs: public routes go through it" },
      { k: "dim", t: "cargo test: 14 passed" },
      { k: "prompt", t: "" },
    ],
  },
  {
    id: "hero",
    name: "hero copy",
    folder: "site",
    path: "~/Coding/site",
    agent: "claude",
    status: "waiting",
    mb: 288,
    session: "c7d2f8e1-5a4b-4c3d-8e9f-1a2b3c4d5e6f",
    lines: [
      { k: "you", t: "rewrite the hero so it says what we do in one line" },
      { k: "agent", t: "Three options:" },
      { k: "out", t: "1. Your agents, exactly where you left them." },
      { k: "out", t: "2. Every agent session, in one window." },
      { k: "out", t: "3. Close it, reboot, crash. Your tabs come back." },
      { k: "agent", t: "Which one should I use?" },
      { k: "prompt", t: "" },
    ],
  },
  {
    id: "dark",
    name: "dark mode",
    folder: "site",
    path: "~/Coding/site",
    agent: "claude",
    status: "asleep",
    mb: 295,
    session: "9e8d7c6b-1f2e-4d3c-a4b5-6c7d8e9f0a1b",
    lines: [
      { k: "you", t: "add a dark mode switch to the settings page" },
      { k: "agent", t: "Done. It follows the system until you pick one." },
      { k: "tool", t: "Update(app/settings/page.tsx)" },
      { k: "out", t: "3 files changed" },
      { k: "prompt", t: "" },
    ],
  },
  {
    id: "notes",
    name: "release notes",
    folder: "",
    path: "~/Coding/kennel",
    agent: "codex",
    status: "running",
    mb: 241,
    session: "019a40b7-3e21-7c55-8d0a-2f6e9b1c4d72",
    lines: [
      { k: "you", t: "draft the notes for 0.1.0 from the changelog" },
      { k: "agent", t: "Wrote RELEASE.md: six headline features and the install steps." },
      { k: "prompt", t: "" },
    ],
  },
  {
    id: "dots",
    name: "dotfiles",
    folder: "",
    path: "~/.dotfiles",
    agent: "shell",
    status: "asleep",
    mb: 6,
    lines: [{ k: "prompt", t: "" }],
  },
];

type Phase = "open" | "closing" | "closed" | "opening";

function resumeCommand(tab: Tab) {
  if (tab.agent === "claude") return `claude --resume ${tab.session}`;
  if (tab.agent === "codex") return `codex resume ${tab.session}`;
  return null;
}

export function WindowDemo() {
  const [tabs, setTabs] = useState(TABS);
  const [active, setActive] = useState("login");
  // Which tab just woke, so only its lines play in. Switching between awake
  // tabs happens all day, so that stays instant.
  const [woke, setWoke] = useState<{ id: string; n: number } | null>(null);
  const [phase, setPhase] = useState<Phase>("open");
  const timers = useRef<number[]>([]);

  useEffect(() => () => timers.current.forEach(clearTimeout), []);

  const later = (ms: number, fn: () => void) => {
    timers.current.push(window.setTimeout(fn, ms));
  };

  const wake = (id: string, status: Status) => {
    setTabs((ts) => ts.map((t) => (t.id === id ? { ...t, status: "working" } : t)));
    setWoke((w) => ({ id, n: (w?.n ?? 0) + 1 }));
    later(900, () =>
      setTabs((ts) => ts.map((t) => (t.id === id ? { ...t, status } : t))),
    );
  };

  const open = (tab: Tab) => {
    if (phase !== "open") return;
    setActive(tab.id);
    // Awake again, it is back to what it was doing.
    const was = TABS.find((t) => t.id === tab.id)?.status;
    if (tab.status === "asleep") wake(tab.id, was && was !== "asleep" ? was : "running");
  };

  const restart = () => {
    if (phase !== "open") return;
    setPhase("closing");
    later(320, () => setPhase("closed"));
    later(1500, () => {
      // Everything comes back asleep, as kennel does after a restart.
      setTabs((ts) => ts.map((t) => ({ ...t, status: "asleep" })));
      setWoke(null);
      setPhase("opening");
    });
    // Long enough for the rows' staggered entrance to finish.
    later(2150, () => {
      setPhase("open");
      const original = TABS.find((t) => t.id === active);
      wake(active, original?.status === "asleep" ? "running" : (original?.status ?? "running"));
    });
  };

  const current = tabs.find((t) => t.id === active)!;
  const awake = tabs.filter((t) => t.status !== "asleep");
  const groups = groupTabs(tabs);
  const hidden = phase === "closing" || phase === "closed";
  const playing = woke?.id === current.id;

  return (
    <div className="w-full">
      <div className="relative overflow-hidden rounded-[14px] bg-base surface">
        <div
          className="flex flex-col transition-[opacity,transform,filter] duration-300 ease-(--ease-out) md:h-[468px] md:flex-row"
          style={{
            opacity: hidden ? 0 : 1,
            transform: hidden ? "scale(0.985)" : "none",
            filter: hidden ? "blur(4px)" : "none",
          }}
          aria-hidden={hidden}
        >
          {/* Sidebar */}
          <aside className="flex flex-col border-line bg-mantle md:w-[248px] md:flex-none md:border-r">
            <div className="flex h-11 items-center gap-2 px-3.5 pt-1">
              <span className="text-[13px] font-semibold">kennel</span>
              <span className="ml-auto font-mono text-[11px] tabular-nums text-subtle">
                {awake.length}/{tabs.length}
              </span>
              <FolderPlus className="size-3.5 text-subtle" strokeWidth={1.5} aria-hidden />
              <Plus className="size-3.5 text-subtle" strokeWidth={1.5} aria-hidden />
              <PanelLeft className="size-3.5 text-subtle" strokeWidth={1.5} aria-hidden />
            </div>
            <nav className="flex-1 space-y-0.5 px-2 pb-2" aria-label="tabs">
              {groups.map((g, gi) => (
                <div key={g.folder || `loose-${gi}`}>
                  {g.folder && (
                    <div className="flex h-8 items-center gap-1.5 px-1.5 text-[12.5px] text-muted">
                      <ChevronDown className="size-3 text-subtle" strokeWidth={1.75} aria-hidden />
                      <Folder className="size-3.5 text-subtle" strokeWidth={1.5} aria-hidden />
                      <span>{g.folder}</span>
                      <span className="ml-auto pr-1 font-mono text-[11px] text-subtle">
                        {g.tabs.length}
                      </span>
                    </div>
                  )}
                  {g.tabs.map((tab) => (
                    <Row
                      key={tab.id}
                      tab={tab}
                      indent={!!g.folder}
                      selected={tab.id === active}
                      onClick={() => open(tab)}
                      delay={phase === "opening" ? tabs.indexOf(tab) * 40 : null}
                    />
                  ))}
                </div>
              ))}
            </nav>
            <div className="hidden space-y-0.5 border-t border-line p-2 md:block">
              <Foot icon={<Plus className="size-3.5" strokeWidth={1.5} />} label="new tab" keys="alt+n" />
              <Foot icon={<Search className="size-3.5" strokeWidth={1.5} />} label="open a session" keys="alt+g" />
              <Foot icon={<Settings className="size-3.5" strokeWidth={1.5} />} label="settings" keys="ctrl+," />
            </div>
          </aside>

          {/* Pane */}
          <section className="flex h-[340px] min-w-0 flex-1 flex-col border-t border-line md:h-auto md:border-t-0">
            <header className="flex h-10 flex-none items-center gap-2 border-b border-line px-4 text-[12.5px]">
              <span className="truncate font-semibold">{current.name}</span>
              <span className="hidden truncate font-mono text-[11.5px] text-subtle sm:inline">
                {current.path}
              </span>
              <span className="flex items-center gap-1.5 text-muted">
                <StatusMark status={current.status} />
                <span className="hidden sm:inline">{statusWord(current.status)}</span>
              </span>
              {current.status !== "asleep" && (
                <span className="font-mono text-[11.5px] tabular-nums text-subtle">
                  {current.mb} MB
                </span>
              )}
              <button
                type="button"
                onClick={restart}
                className="press relative ml-auto flex h-7 items-center gap-1.5 rounded-md px-2 text-[12px] text-muted transition-colors duration-150 hover:bg-raised hover:text-fg"
              >
                <Power className="size-3.5" strokeWidth={1.75} aria-hidden />
                close kennel
              </button>
            </header>
            <Terminal key={`${current.id}-${playing ? woke?.n : "still"}`} tab={current} play={playing} />
          </section>
        </div>

        {/* While it is closed */}
        <div
          className="pointer-events-none absolute inset-0 flex flex-col items-center justify-center gap-2 text-center transition-opacity duration-300"
          style={{ opacity: phase === "closed" ? 1 : 0 }}
          aria-live="polite"
        >
          {phase === "closed" && (
            <>
              <p className="text-[15px] font-medium">kennel is closed</p>
              <p className="max-w-[28ch] text-[13px] text-subtle">
                Your sessions stay on disk. Opening it again…
              </p>
            </>
          )}
        </div>
      </div>
    </div>
  );
}

function statusWord(s: Status) {
  return s === "waiting" ? "waiting on you" : s;
}

function groupTabs(tabs: Tab[]) {
  const groups: { folder: string; tabs: Tab[] }[] = [];
  for (const t of tabs) {
    const last = groups[groups.length - 1];
    if (last && last.folder === t.folder) last.tabs.push(t);
    else groups.push({ folder: t.folder, tabs: [t] });
  }
  return groups;
}

function Row({
  tab,
  indent,
  selected,
  onClick,
  delay,
}: {
  tab: Tab;
  indent: boolean;
  selected: boolean;
  onClick: () => void;
  delay: number | null;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      aria-current={selected ? "true" : undefined}
      className={`relative flex w-full items-start gap-2.5 rounded-lg py-2 pr-2.5 text-left transition-colors duration-150 ${
        indent ? "pl-5" : "pl-2.5"
      } ${selected ? "bg-raised" : "hover:bg-raised/60"} ${delay !== null ? "rise" : ""}`}
      style={delay !== null ? { animationDelay: `${delay}ms`, animationDuration: "420ms" } : undefined}
    >
      {selected && (
        <span className="absolute top-2 bottom-2 left-0 w-[3px] rounded-full bg-accent" aria-hidden />
      )}
      <span className="mt-[5px]">
        <StatusMark status={tab.status} />
      </span>
      <span className="min-w-0 flex-1">
        <span
          className={`block truncate text-[13px] leading-5 ${
            tab.status === "asleep" ? "text-muted" : "text-fg"
          }`}
        >
          {tab.name}
        </span>
        <span className="flex items-center gap-1 font-mono text-[11px] leading-4 text-subtle">
          {tab.agent !== "shell" && <GitBranch className="size-3" strokeWidth={1.5} aria-hidden />}
          <span className="truncate">
            {tab.agent !== "shell" ? "main " : ""}
            {tab.path}
          </span>
        </span>
      </span>
      <span className="flex flex-col items-end gap-0.5 pt-[3px]">
        <AgentGlyph agent={tab.agent} className="text-subtle" />
        {tab.status !== "asleep" && (
          <span className="font-mono text-[10.5px] tabular-nums text-subtle">{tab.mb} MB</span>
        )}
      </span>
    </button>
  );
}

function Foot({ icon, label, keys }: { icon: React.ReactNode; label: string; keys: string }) {
  return (
    <div className="flex h-8 items-center gap-2 px-2 text-[12.5px] text-muted">
      <span className="text-subtle">{icon}</span>
      {label}
      <span className="ml-auto">
        <Keys keys={keys} />
      </span>
    </div>
  );
}

function Terminal({ tab, play }: { tab: Tab; play: boolean }) {
  const command = resumeCommand(tab);
  const lines: (Line & { cmd?: boolean })[] = [];
  if (play && command) lines.push({ k: "dim", t: `${tab.path} $ ${command}`, cmd: true });
  if (tab.status === "asleep") {
    return (
      <div className="flex flex-1 flex-col items-center justify-center gap-3 px-6 text-center">
        <StatusMark status="asleep" />
        <p className="text-[13px] text-muted">
          {tab.name} is asleep, using no memory.
        </p>
        <p className="text-[12.5px] text-subtle">Click it, or press enter, to wake the same session.</p>
      </div>
    );
  }
  const shown = tab.agent === "shell" ? [{ k: "prompt", t: "" } as Line] : tab.lines;
  lines.push(...shown);
  return (
    <div className="flex-1 overflow-hidden px-4 py-3 font-mono text-[12px] leading-[1.7]">
      {lines.map((l, i) => (
        <div
          key={i}
          className={play ? "line-in" : undefined}
          style={play ? { animationDelay: `${120 + i * 55}ms` } : undefined}
        >
          <TermLine line={l} path={tab.path} agent={tab.agent} />
        </div>
      ))}
    </div>
  );
}

function Caret() {
  return <span className="caret inline-block h-[1.1em] w-[0.55em] translate-y-[3px] bg-fg/80" />;
}

function TermLine({ line, path, agent }: { line: Line & { cmd?: boolean }; path: string; agent: Agent }) {
  switch (line.k) {
    case "you":
      return (
        <p className="mb-1 truncate rounded bg-raised/70 px-2 text-fg">
          <span className="text-subtle">&gt; </span>
          {line.t}
        </p>
      );
    case "agent":
      return (
        <p className="truncate text-fg">
          <span className="text-fg">⏺ </span>
          {line.t}
        </p>
      );
    case "tool":
      return (
        <p className="truncate text-fg">
          <span className="text-ok">⏺ </span>
          <span className="font-semibold">{line.t.split("(")[0]}</span>
          <span className="text-muted">({line.t.split("(")[1]}</span>
        </p>
      );
    case "out":
      return <p className="truncate pl-4 text-muted">⎿ {line.t}</p>;
    case "dim":
      return <p className={`truncate ${line.cmd ? "mb-2 text-subtle" : "text-accent"}`}>{line.t}</p>;
    case "prompt":
      // Each program's own input: claude and codex draw a box to type in,
      // a shell its prompt.
      if (agent === "shell")
        return (
          <p className="mt-1 text-fg">
            <span className="text-blue">{path}</span> <span className="text-subtle">$</span> <Caret />
          </p>
        );
      return (
        <div className="mt-3 rounded-md border border-line-strong px-3 py-1.5 text-fg">
          <span className="text-subtle">{agent === "claude" ? ">" : "›"}</span> <Caret />
        </div>
      );
  }
}
