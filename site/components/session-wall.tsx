"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import { Search } from "lucide-react";
import { AgentGlyph, Keys, type Agent } from "./marks";

// Made up, but the kind of thing that piles up in ~/.claude and ~/.codex.
const TITLES: [string, string, Agent, string][] = [
  ["fix login 500 on plus-sign emails", "api", "claude", "the email is URL-decoded twice"],
  ["token bucket rate limiter", "api", "codex", "60 requests a minute per key"],
  ["move auth to its own crate", "api", "claude", "split the session store out of auth"],
  ["hero copy for the landing page", "site", "claude", "your agents, exactly where you left them"],
  ["dark mode switch in settings", "site", "claude", "follows the system until you pick one"],
  ["flaky upload test on CI", "site", "codex", "the temp folder was shared between tests"],
  ["nvim lsp keeps restarting", "dotfiles", "claude", "two clients attached to the same buffer"],
  ["draft release notes for 0.1.0", "kennel", "codex", "six headline features"],
  ["postgres migration for teams", "api", "claude", "add a nullable column first, backfill later"],
  ["why is the docker image 2 GB", "api", "codex", "node_modules copied before the build stage"],
  ["stripe webhook retries", "billing", "claude", "make the handler idempotent on event id"],
  ["invoice pdf has the wrong font", "billing", "codex", "the font was never embedded"],
  ["react hydration warning on /pricing", "site", "claude", "Date.now() rendered on the server"],
  ["onboarding emails in resend", "site", "codex", "three emails over the first week"],
  ["k8s pod stuck in crashloop", "infra", "claude", "the readiness probe hit the wrong port"],
  ["terraform plan wants to delete the bucket", "infra", "claude", "the resource was renamed"],
  ["cut cold start under 1s", "api", "codex", "lazy-load the pdf renderer"],
  ["add search to the docs", "site", "claude", "pagefind at build time, no server"],
  ["swift ui list jumps on scroll", "ios", "claude", "ids changed on every render"],
  ["android build fails after gradle bump", "android", "codex", "kotlin plugin version mismatch"],
  ["refactor the payment form", "billing", "claude", "one state machine instead of six booleans"],
  ["memory leak in the websocket server", "realtime", "codex", "listeners never removed on close"],
  ["presence dots for the editor", "realtime", "claude", "heartbeat every 15 seconds"],
  ["csv import chokes on quotes", "api", "codex", "use a real parser, not split"],
  ["write tests for the scheduler", "api", "claude", "a fake clock makes them instant"],
  ["sql query takes 4 seconds", "api", "claude", "missing index on team_id"],
  ["i18n for the dashboard", "site", "codex", "extract strings, then hindi first"],
  ["og images per blog post", "site", "claude", "render them at build time"],
  ["fix the zsh prompt lag", "dotfiles", "codex", "git status on every keystroke"],
  ["niri keybinds for screenshots", "dotfiles", "claude", "print, then ctrl+print for a window"],
  ["port the cli to windows", "kennel", "claude", "named pipes instead of a unix socket"],
  ["session library page", "kennel", "codex", "group by project, then by day"],
  ["why does codex ignore my AGENTS.md", "kennel", "claude", "it was in the wrong folder"],
  ["benchmark startup time", "kennel", "codex", "first window in about a second"],
  ["auth with passkeys", "api", "claude", "webauthn on login, password as fallback"],
  ["rate limit the public api", "api", "codex", "per key, not per ip"],
  ["clean up feature flags", "site", "claude", "nine flags were never turned off"],
  ["move images to r2", "infra", "codex", "presigned uploads from the browser"],
  ["the build is slow on ci", "infra", "claude", "cache the cargo registry and target"],
  ["chart tooltips cut off", "dashboard", "codex", "flip them near the right edge"],
  ["export the dashboard as pdf", "dashboard", "claude", "print styles were enough"],
  ["empty state for new teams", "dashboard", "claude", "one sample project to start"],
  ["typo in the pricing table", "site", "codex", "per month, not per mounth"],
  ["review the open pull requests", "api", "claude", "two need tests, one is ready"],
  ["upgrade to next 16", "site", "codex", "params are a promise now"],
  ["the game loop stutters", "engine", "claude", "fixed timestep with interpolation"],
  ["engine sound sounds like a fan", "engine", "claude", "mix the exhaust pulses per cylinder"],
  ["parse the keyboard's protocol", "keyboard", "codex", "the report id is the first byte"],
  ["minecraft mod crashes on join", "mod", "claude", "a client class loaded on the server"],
  ["vote counter for two buttons", "polls", "codex", "durable object per poll"],
  ["meme generator text placement", "memes", "claude", "measure the box before wrapping"],
  ["shazam on a round screen", "music", "codex", "fingerprint on the board itself"],
  ["make the toast feel better", "ui", "claude", "ease out, 400ms, from the same edge"],
  ["hold to delete button", "ui", "claude", "clip-path fills over two seconds"],
  ["drawer that you can flick", "ui", "codex", "velocity decides, not distance"],
  ["thesis notes into flashcards", "notes", "claude", "one card per definition"],
  ["sort my downloads folder", "home", "codex", "by type, then by month"],
  ["what did I change yesterday", "kennel", "claude", "three commits on the picker"],
  ["write a launch post", "kennel", "claude", "lead with the restart"],
  ["fix the tray icon on gnome", "kennel", "codex", "it needs the appindicator extension"],
];

const ROWS = 8;
// Pixels a second the slowest row moves, and how quickly the wall gathers
// or loses speed: about a third of a second to most of the way.
const SPEED = 22;
const EASE_TIME = 0.32;

function Chip({ t, q }: { t: (typeof TITLES)[number]; q: string }) {
  const [title, folder, agent, said] = t;
  const hay = `${title} ${folder} ${said}`.toLowerCase();
  const hit = q.length > 0 && hay.includes(q);
  const dim = q.length > 0 && !hit;
  return (
    <span
      className={`inline-flex flex-none items-center gap-2 rounded-lg px-3 py-1.5 font-mono text-[13px] whitespace-nowrap transition-[opacity,background-color,color] duration-300 ease-(--ease-out) ${
        hit ? "bg-accent/15 text-fg" : "text-muted"
      }`}
      style={{ opacity: dim ? 0.12 : hit ? 1 : 0.5 }}
    >
      <AgentGlyph agent={agent} className={hit ? "text-accent" : "opacity-60"} />
      {title}
      <span className="opacity-50">~/{folder}</span>
    </span>
  );
}

// The rows drift on their own clock instead of a CSS animation, so that
// stopping (a pointer over the wall, or a search) slows them to a halt and
// letting go brings them back up to speed, rather than freezing in place.
function useDrift(rows: React.RefObject<(HTMLDivElement | null)[]>, held: boolean) {
  const target = useRef(1);
  const kick = useRef<() => void>(() => {});

  useEffect(() => {
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    let speed = 1;
    let frame = 0;
    let last = 0;
    let visible = false;
    const offsets = new Array(ROWS).fill(0);
    const step = (now: number) => {
      const dt = last ? Math.min((now - last) / 1000, 0.05) : 0;
      last = now;
      speed += (target.current - speed) * (1 - Math.exp(-dt / EASE_TIME));
      if (Math.abs(target.current - speed) < 0.001) speed = target.current;
      rows.current.forEach((row, r) => {
        if (!row) return;
        const half = row.scrollWidth / 2;
        const v = SPEED * (1 + (r % 3) * 0.35) * (r % 2 ? -1 : 1);
        offsets[r] = (((offsets[r] - v * speed * dt) % half) + half) % half;
        row.style.transform = `translate3d(${-offsets[r]}px,0,0)`;
      });
      // At rest and meant to stay there, nothing ticks.
      if (visible && !(speed === 0 && target.current === 0)) frame = requestAnimationFrame(step);
      else frame = 0;
    };
    const start = () => {
      if (!frame && visible) {
        last = 0;
        frame = requestAnimationFrame(step);
      }
    };
    kick.current = start;
    const io = new IntersectionObserver(([e]) => {
      visible = e.isIntersecting;
      start();
    });
    const first = rows.current[0]?.parentElement?.parentElement;
    if (first) io.observe(first);
    return () => {
      io.disconnect();
      cancelAnimationFrame(frame);
    };
  }, [rows]);

  useEffect(() => {
    target.current = held ? 0 : 1;
    kick.current();
  }, [held]);
}

export function SessionWall() {
  const [query, setQuery] = useState("");
  const [over, setOver] = useState(false);
  const q = query.trim().toLowerCase();
  const rowEls = useRef<(HTMLDivElement | null)[]>([]);
  const rows = useMemo(
    () =>
      Array.from({ length: ROWS }, (_, r) => {
        // Every row holds every title once, from a different start, so a
        // match lights up all across the wall.
        const start = (r * 17) % TITLES.length;
        return [...TITLES.slice(start), ...TITLES.slice(0, start)];
      }),
    [],
  );
  useDrift(rowEls, over || q.length > 0);
  const found = q ? TITLES.filter((t) => `${t[0]} ${t[1]} ${t[3]}`.toLowerCase().includes(q)) : [];

  return (
    <div
      className="relative"
      onPointerEnter={(e) => e.pointerType === "mouse" && setOver(true)}
      onPointerLeave={() => setOver(false)}
    >
      <div
        className="space-y-2.5 overflow-hidden py-2 [mask-image:linear-gradient(90deg,transparent,black_12%,black_88%,transparent)]"
        aria-hidden
      >
        {rows.map((row, r) => (
          <div key={r} className="flex">
            <div
              ref={(el) => {
                rowEls.current[r] = el;
              }}
              className="flex gap-2 pr-2 will-change-transform"
            >
              {[...row, ...row].map((t, i) => (
                <Chip key={i} t={t} q={q} />
              ))}
            </div>
          </div>
        ))}
      </div>

      <div className="pointer-events-none absolute inset-0 flex items-center justify-center px-5">
        <label className="pointer-events-auto block w-full max-w-[540px] cursor-text rounded-2xl bg-base/90 backdrop-blur-md transition-shadow duration-200 ease-(--ease-out) surface focus-within:shadow-[0_0_0_1.5px_color-mix(in_oklab,var(--color-accent)_70%,transparent),0_30px_60px_-30px_rgb(0_0_0/0.55)]">
          <span className="flex h-14 items-center gap-3 px-5">
            <Search className="size-[18px] flex-none text-subtle" strokeWidth={1.75} aria-hidden />
            <input
              id="session-search"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="search every session: try auth, twice or tray"
              className="h-full min-w-0 flex-1 bg-transparent text-[16px] text-fg outline-none placeholder:text-subtle"
              aria-label="search sessions"
              spellCheck={false}
              autoComplete="off"
            />
            <span className="hidden sm:inline-flex">
              <Keys keys="alt+g" />
            </span>
          </span>
          <span className="block border-t border-line px-5 py-3 text-[12.5px] text-subtle" aria-live="polite">
            {q
              ? found.length
                ? `${found.length} session${found.length === 1 ? "" : "s"}, by title, folder or something the agent said. Enter opens one in a tab.`
                : `Nothing says “${query.trim()}”. Try “auth”.`
              : `${TITLES.length} sessions from every project, from any terminal, any date.`}
          </span>
        </label>
      </div>
    </div>
  );
}
