import type { Agent, Status } from "@/components/ui/marks";

// What the hero window shows: the tabs of a made-up kennel, laid out like
// the app's sidebar, with what each one's terminal says. Memory figures are
// illustrative per-tab numbers, not measurements.

// "more" continues the output above it, "add" and "del" are the lines of a
// diff an edit shows.
export type LineKind = "you" | "agent" | "tool" | "out" | "more" | "add" | "del" | "spin" | "cmd" | "prompt";
export type Line = { k: LineKind; t: string };

export type TabDef = {
  id: string;
  name: string;
  folder: "api" | "site" | "";
  branch?: string;
  path: string;
  agent: Agent;
  /** How the tab is when the loop starts. */
  status: Status;
  /** What it settles to after it wakes. */
  wakesTo: Status;
  mb: number;
  /** Uncommitted changes in its folder: a dot at the end of its one-line row. */
  changes?: boolean;
  session?: string;
  /** For a tab that asks you something: how many lines it shows while it
      waits. The lines after that are your answer and what it does next. */
  waitAt?: number;
  lines: Line[];
};

export const TABS: TabDef[] = [
  {
    id: "login",
    name: "fix login 500",
    folder: "api",
    branch: "main",
    path: "~/Coding/api",
    agent: "claude",
    status: "working",
    wakesTo: "running",
    mb: 312,
    changes: true,
    session: "4b1e9a07-2c5d-4f1e-9a3b-7d0c2e8f6a14",
    // The first HISTORY lines are on screen when the page loads; the rest
    // stream in.
    lines: [
      { k: "you", t: "login returns 500 when the email has a plus sign in it" },
      { k: "agent", t: "I'll check how the email is parsed before the lookup." },
      { k: "tool", t: 'Search(pattern: "decode", path: "src/auth")' },
      { k: "out", t: "Found 3 files" },
      { k: "tool", t: "Read(src/auth/login.rs)" },
      { k: "out", t: "Read 84 lines" },
      { k: "tool", t: "Read(src/auth/email.rs)" },
      { k: "out", t: "Read 41 lines" },
      { k: "agent", t: 'The form parser already decodes the email, and normalize_email' },
      { k: "more", t: 'decodes it again, so "+" turns into a space and the lookup fails.' },
      { k: "tool", t: "Update(src/auth/email.rs)" },
      { k: "out", t: "Updated src/auth/email.rs with 1 addition and 2 removals" },
      { k: "del", t: "18   let raw = urlencoding::decode(input)?;" },
      { k: "del", t: "19   let email = raw.trim().to_lowercase();" },
      { k: "add", t: "18   let email = input.trim().to_lowercase();" },
      { k: "tool", t: "Write(tests/login_plus.rs)" },
      { k: "out", t: "Wrote 22 lines to tests/login_plus.rs" },
      { k: "tool", t: "Bash(cargo test auth)" },
      { k: "spin", t: "Running 15 tests (esc to interrupt)" },
    ],
  },
  {
    id: "limiter",
    name: "rate limiter",
    folder: "api",
    branch: "main",
    path: "~/Coding/api",
    agent: "codex",
    status: "asleep",
    wakesTo: "running",
    mb: 268,
    session: "019a3c2e-77b1-7d40-9f12-5c1d0e8a4b3f",
    lines: [
      { k: "you", t: "add a token bucket limiter to the public routes" },
      { k: "tool", t: "Read(src/routes.rs)" },
      { k: "out", t: "Read 112 lines" },
      { k: "tool", t: "Write(src/middleware/rate_limit.rs)" },
      { k: "out", t: "Wrote 64 lines to src/middleware/rate_limit.rs" },
      { k: "tool", t: "Update(src/routes.rs)" },
      { k: "out", t: "Updated src/routes.rs with 3 additions" },
      { k: "agent", t: "Added RateLimit middleware: 60 requests a minute per key." },
      { k: "out", t: "src/middleware/rate_limit.rs (new)" },
      { k: "out", t: "src/routes.rs: public routes go through it" },
      { k: "agent", t: "cargo test: 14 passed." },
      { k: "prompt", t: "" },
    ],
  },
  {
    id: "hero",
    name: "hero copy",
    folder: "site",
    branch: "main",
    path: "~/Coding/site",
    agent: "claude",
    status: "working",
    wakesTo: "running",
    mb: 288,
    session: "c7d2f8e1-5a4b-4c3d-8e9f-1a2b3c4d5e6f",
    waitAt: 11,
    lines: [
      { k: "you", t: "rewrite the hero so it says what we do in one line" },
      { k: "tool", t: "Read(app/page.tsx)" },
      { k: "out", t: "Read 96 lines" },
      { k: "tool", t: "Read(components/hero.tsx)" },
      { k: "out", t: "Read 58 lines" },
      { k: "agent", t: "The headline is two sentences now. Three options:" },
      { k: "out", t: "1. Your agents, exactly where you left them." },
      { k: "out", t: "2. Every agent session, in one window." },
      { k: "out", t: "3. Close it, reboot, crash. Your tabs come back." },
      { k: "agent", t: "Which one should I use?" },
      { k: "prompt", t: "" },
      // Your answer, and what it does with it.
      { k: "you", t: "1" },
      { k: "agent", t: "Going with 1." },
      { k: "tool", t: "Update(components/hero.tsx)" },
      { k: "out", t: "Updated components/hero.tsx with 1 addition and 2 removals" },
      { k: "del", t: "21   <h1>Run all your coding agents.</h1>" },
      { k: "del", t: "22   <p>Every session in one place.</p>" },
      { k: "add", t: "21   <h1>Your agents, exactly where you left them.</h1>" },
      { k: "prompt", t: "" },
    ],
  },
  {
    id: "dark",
    name: "dark mode",
    folder: "site",
    branch: "dark-mode",
    path: "~/Coding/site",
    agent: "claude",
    status: "asleep",
    wakesTo: "running",
    mb: 295,
    changes: true,
    session: "9e8d7c6b-1f2e-4d3c-a4b5-6c7d8e9f0a1b",
    lines: [
      { k: "you", t: "add a dark mode switch to the settings page" },
      { k: "tool", t: "Read(app/settings/page.tsx)" },
      { k: "out", t: "Read 140 lines" },
      { k: "tool", t: "Write(lib/theme.ts)" },
      { k: "out", t: "Wrote 31 lines to lib/theme.ts" },
      { k: "tool", t: "Update(app/settings/page.tsx)" },
      { k: "out", t: "Updated app/settings/page.tsx with 12 additions" },
      { k: "tool", t: "Update(app/layout.tsx)" },
      { k: "out", t: "Updated app/layout.tsx with 2 additions and 1 removal" },
      { k: "agent", t: "Done. It follows the system until you pick one." },
      { k: "you", t: "and remember the choice after a reload" },
      { k: "tool", t: "Update(lib/theme.ts)" },
      { k: "out", t: "Updated lib/theme.ts with 4 additions" },
      { k: "add", t: "12   const saved = localStorage.getItem(\"theme\");" },
      { k: "add", t: "13   if (saved) return saved as Theme;" },
      { k: "agent", t: "It's saved now, and the system choice is the fallback." },
      { k: "prompt", t: "" },
    ],
  },
  {
    id: "notes",
    name: "release notes",
    folder: "",
    branch: "main",
    path: "~/Coding/kennel",
    agent: "codex",
    status: "running",
    wakesTo: "running",
    mb: 241,
    session: "019a40b7-3e21-7c55-8d0a-2f6e9b1c4d72",
    lines: [
      { k: "you", t: "draft the notes for 0.1.0 from the changelog" },
      { k: "tool", t: "Read(CHANGELOG.md)" },
      { k: "out", t: "Read 212 lines" },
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
    wakesTo: "running",
    mb: 6,
    lines: [{ k: "prompt", t: "" }],
  },
];

// Sessions on disk, as the alt+g picker lists them. Some are open as tabs;
// the rest open into a new one.
export type DiskSession = {
  title: string;
  folder: "api" | "site" | "kennel";
  agent: Agent;
  when: string;
  tab?: string;
  session: string;
};

export const SESSIONS: DiskSession[] = [
  { title: "fix login 500 on plus-sign emails", folder: "api", agent: "claude", when: "now", tab: "login", session: "4b1e9a07-2c5d-4f1e-9a3b-7d0c2e8f6a14" },
  { title: "hero copy for the landing page", folder: "site", agent: "claude", when: "now", tab: "hero", session: "c7d2f8e1-5a4b-4c3d-8e9f-1a2b3c4d5e6f" },
  { title: "draft release notes for 0.1.0", folder: "kennel", agent: "codex", when: "today", tab: "notes", session: "019a40b7-3e21-7c55-8d0a-2f6e9b1c4d72" },
  { title: "move auth to its own crate", folder: "api", agent: "claude", when: "yesterday", session: "0f4f834e-19a3-4c2e-b7d1-6a5e2c9f8b10" },
  { title: "auth with passkeys", folder: "api", agent: "claude", when: "3 days", session: "5d21c0aa-8e4f-4b7a-9c3d-2f1e0b9a8c7d" },
  { title: "token bucket rate limiter", folder: "api", agent: "codex", when: "4 days", tab: "limiter", session: "019a3c2e-77b1-7d40-9f12-5c1d0e8a4b3f" },
  { title: "dark mode switch in settings", folder: "site", agent: "claude", when: "last week", tab: "dark", session: "9e8d7c6b-1f2e-4d3c-a4b5-6c7d8e9f0a1b" },
  { title: "why the oauth redirect loops", folder: "site", agent: "codex", when: "2 weeks", session: "019a1f77-0c4b-7e2a-8d63-91b5f0e2c4a8" },
];

export function matchSessions(q: string) {
  const s = q.trim().toLowerCase();
  if (!s) return SESSIONS.slice(0, 6);
  return SESSIONS.filter((x) => `${x.title} ${x.folder}`.toLowerCase().includes(s)).slice(0, 6);
}

export function resumeLine(agent: Agent, path: string, session?: string) {
  if (!session || agent === "shell") return null;
  return `${agent === "claude" ? "claude --resume" : "codex resume"} ${session}`;
}

// A tab opened from the picker, for a session that had none.
export function tabFromSession(s: DiskSession): TabDef {
  return {
    id: `s-${s.session.slice(0, 8)}`,
    name: s.title.split(" ").slice(0, 3).join(" "),
    folder: s.folder === "kennel" ? "" : s.folder,
    branch: "main",
    path: `~/Coding/${s.folder}`,
    agent: s.agent,
    status: "asleep",
    wakesTo: "running",
    mb: 274,
    session: s.session,
    lines: [
      { k: "you", t: s.title },
      { k: "agent", t: "Picking up where we stopped." },
      { k: "prompt", t: "" },
    ],
  };
}
