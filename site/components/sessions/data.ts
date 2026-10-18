import type { Agent } from "@/components/ui/marks";

// Sixty made-up sessions, the kind that pile up in ~/.claude and ~/.codex:
// a title, the project, which agent, and one thing the agent said (so a
// search finds what was said, not only titles).
type Row = [title: string, project: string, agent: Agent, said: string];

const ROWS: Row[] = [
  ["move auth to its own crate", "api", "claude", "split the session store out of auth"],
  ["fix login 500 on plus-sign emails", "api", "claude", "the email is URL-decoded twice"],
  ["token bucket rate limiter", "api", "codex", "60 requests a minute per key"],
  ["hero copy for the landing page", "site", "claude", "your agents, exactly where you left them"],
  ["dark mode switch in settings", "site", "claude", "follows the system until you pick one"],
  ["flaky upload test on ci", "site", "codex", "the temp folder was shared between tests"],
  ["editor lsp keeps restarting", "dotfiles", "claude", "two clients attached to the same buffer"],
  ["draft release notes for 0.1.0", "kennel", "codex", "six headline features"],
  ["migration for team accounts", "api", "claude", "add a nullable column first, backfill later"],
  ["why the container image is 2 GB", "api", "codex", "dependencies copied before the build stage"],
  ["payment webhook retries", "billing", "claude", "make the handler idempotent on event id"],
  ["invoice pdf has the wrong font", "billing", "codex", "the font was never embedded"],
  ["hydration warning on /pricing", "site", "claude", "the date was rendered on the server"],
  ["onboarding emails", "site", "codex", "three emails over the first week"],
  ["pod stuck restarting", "infra", "claude", "the readiness probe hit the wrong port"],
  ["infra plan wants to delete the bucket", "infra", "claude", "the resource was renamed"],
  ["cut cold start under 1s", "api", "codex", "lazy-load the pdf renderer"],
  ["add search to the docs", "site", "claude", "build the index at build time, no server"],
  ["list jumps on scroll in the ios app", "ios", "claude", "ids changed on every render"],
  ["android build fails after the bump", "android", "codex", "plugin version mismatch"],
  ["refactor the payment form", "billing", "claude", "one state machine instead of six booleans"],
  ["memory leak in the websocket server", "realtime", "codex", "listeners never removed on close"],
  ["presence dots for the editor", "realtime", "claude", "heartbeat every 15 seconds"],
  ["csv import chokes on quotes", "api", "codex", "use a real parser, not split"],
  ["write tests for the scheduler", "api", "claude", "a fake clock makes them instant"],
  ["sql query takes 4 seconds", "api", "claude", "missing index on team_id"],
  ["i18n for the dashboard", "site", "codex", "extract strings, then hindi first"],
  ["og images per blog post", "site", "claude", "render them at build time"],
  ["fix the shell prompt lag", "dotfiles", "codex", "git status on every keystroke"],
  ["keybinds for screenshots", "dotfiles", "claude", "print, then ctrl+print for a window"],
  ["port the cli to windows", "kennel", "claude", "named pipes instead of a unix socket"],
  ["session library page", "kennel", "codex", "group by project, then by day"],
  ["codex ignores my AGENTS.md", "kennel", "claude", "it was in the wrong folder"],
  ["benchmark startup time", "kennel", "codex", "first window in about a second"],
  ["auth with passkeys", "api", "claude", "passkey on login, password as fallback"],
  ["rate limit the public api", "api", "codex", "per key, not per ip"],
  ["clean up feature flags", "site", "claude", "nine flags were never turned off"],
  ["move images to object storage", "infra", "codex", "presigned uploads from the browser"],
  ["the build is slow on ci", "infra", "claude", "cache the registry and the target folder"],
  ["chart tooltips cut off", "dashboard", "codex", "flip them near the right edge"],
  ["export the dashboard as pdf", "dashboard", "claude", "print styles were enough"],
  ["empty state for new teams", "dashboard", "claude", "one sample project to start"],
  ["typo in the pricing table", "site", "codex", "per month, not per mounth"],
  ["review the open pull requests", "api", "claude", "two need tests, one is ready"],
  ["upgrade the router", "site", "codex", "params are a promise now"],
  ["the game loop stutters", "engine", "claude", "fixed timestep with interpolation"],
  ["engine sound is too thin", "engine", "claude", "mix the exhaust pulses per cylinder"],
  ["parse the keyboard's protocol", "keyboard", "codex", "the report id is the first byte"],
  ["game mod crashes on join", "mod", "claude", "a client class loaded on the server"],
  ["vote counter for two buttons", "polls", "codex", "one counter object per poll"],
  ["meme text placement", "memes", "claude", "measure the box before wrapping"],
  ["song id on a round screen", "music", "codex", "fingerprint on the board itself"],
  ["make the toast feel better", "ui", "claude", "ease out, from the same edge"],
  ["hold to delete button", "ui", "claude", "the fill takes two seconds"],
  ["drawer you can flick", "ui", "codex", "velocity decides, not distance"],
  ["thesis notes into flashcards", "notes", "claude", "one card per definition"],
  ["sort my downloads folder", "home", "codex", "by type, then by month"],
  ["what did I change yesterday", "kennel", "claude", "three commits on the picker"],
  ["oauth callback loops twice", "api", "codex", "the state cookie was set on the wrong path"],
  ["fix the tray icon on gnome", "kennel", "codex", "it needs the appindicator extension"],
];

export type WallSession = {
  i: number;
  title: string;
  project: string;
  agent: Agent;
  said: string;
  id: string;
  hay: string;
};

// A stable short id per session (the first 8 hex digits, as kennel shows
// them). The first one is the id the rest of the page uses.
function shortId(i: number, agent: Agent) {
  if (i === 0) return "0f4f834e";
  let h = (i + 1) * 2654435761;
  h = (h ^ (h >>> 13)) >>> 0;
  const hex = h.toString(16).padStart(8, "0").slice(0, 8);
  return agent === "codex" ? `019a${hex.slice(0, 4)}` : hex;
}

export const SESSIONS: WallSession[] = ROWS.map(([title, project, agent, said], i) => ({
  i,
  title,
  project,
  agent,
  said,
  id: shortId(i, agent),
  hay: `${title} ${project} ${said}`.toLowerCase(),
}));

// Deal the sessions into rows, round robin, so neighbours differ.
export function deal(rows: number) {
  const out: WallSession[][] = Array.from({ length: rows }, () => []);
  SESSIONS.forEach((s, i) => out[i % rows].push(s));
  return out;
}

export function resumeCommand(s: WallSession) {
  return s.agent === "codex" ? `codex resume ${s.id}` : `claude --resume ${s.id}`;
}
