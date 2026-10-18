"use client";

import { useMemo, useState } from "react";
import { Search } from "lucide-react";
import { AgentGlyph, Keys, type Agent } from "./marks";

type Session = { title: string; folder: string; agent: Agent; when: string; said: string };

const SESSIONS: Session[] = [
  { title: "fix login 500 on plus-sign emails", folder: "~/Coding/api", agent: "claude", when: "2 min ago", said: "the email is URL-decoded twice" },
  { title: "token bucket rate limiter", folder: "~/Coding/api", agent: "codex", when: "yesterday", said: "60 requests a minute per key" },
  { title: "move auth to its own crate", folder: "~/Coding/api", agent: "claude", when: "3 days ago", said: "split the session store out of auth" },
  { title: "hero copy for the landing page", folder: "~/Coding/site", agent: "claude", when: "today", said: "your agents, exactly where you left them" },
  { title: "dark mode switch in settings", folder: "~/Coding/site", agent: "claude", when: "last week", said: "follows the system until you pick one" },
  { title: "flaky upload test on CI", folder: "~/Coding/site", agent: "codex", when: "Oct 2", said: "the temp folder was shared between tests" },
  { title: "nvim lsp keeps restarting", folder: "~/.dotfiles", agent: "claude", when: "Sep 21", said: "two clients attached to the same buffer" },
  { title: "draft release notes for 0.1.0", folder: "~/Coding/kennel", agent: "codex", when: "today", said: "six headline features and the install steps" },
];

function mark(text: string, q: string) {
  if (!q) return text;
  const i = text.toLowerCase().indexOf(q.toLowerCase());
  if (i < 0) return text;
  return (
    <>
      {text.slice(0, i)}
      <mark className="rounded-[3px] bg-accent/25 text-fg">{text.slice(i, i + q.length)}</mark>
      {text.slice(i + q.length)}
    </>
  );
}

export function PickerDemo() {
  const [q, setQ] = useState("");
  const results = useMemo(() => {
    const s = q.trim().toLowerCase();
    if (!s) return SESSIONS.map((x) => ({ ...x, inside: false }));
    return SESSIONS.flatMap((x) => {
      if (x.title.toLowerCase().includes(s) || x.folder.toLowerCase().includes(s))
        return [{ ...x, inside: false }];
      if (x.said.toLowerCase().includes(s)) return [{ ...x, inside: true }];
      return [];
    });
  }, [q]);

  return (
    <div className="overflow-hidden rounded-[14px] bg-base shadow-[0_0_0_1px_rgb(205_214_244/0.1),0_16px_48px_-20px_rgb(0_0_0/0.7)]">
      <label className="flex h-12 items-center gap-2.5 border-b border-line px-4">
        <Search className="size-4 flex-none text-subtle" strokeWidth={1.75} aria-hidden />
        <input
          value={q}
          onChange={(e) => setQ(e.target.value)}
          placeholder="search every session, try “auth” or “twice”"
          className="h-full min-w-0 flex-1 bg-transparent text-[14px] text-fg outline-none placeholder:text-subtle"
          aria-label="search sessions"
          spellCheck={false}
        />
        <span className="hidden sm:inline-flex">
          <Keys keys="alt+g" />
        </span>
      </label>
      <ul className="h-[312px] overflow-y-auto p-1.5 [scrollbar-width:thin]">
        {results.map((s) => (
          <li
            key={s.title}
            className="flex items-center gap-3 rounded-lg px-2.5 py-2 transition-colors duration-150 hover:bg-raised"
          >
            <AgentGlyph agent={s.agent} className="text-subtle" />
            <span className="min-w-0 flex-1">
              <span className="block truncate text-[13.5px] text-fg">{mark(s.title, q.trim())}</span>
              <span className="block truncate font-mono text-[11.5px] text-subtle">
                {s.inside ? <>said: “{mark(s.said, q.trim())}”</> : mark(s.folder, q.trim())}
              </span>
            </span>
            <span className="flex-none text-[12px] tabular-nums text-subtle">{s.when}</span>
          </li>
        ))}
        {results.length === 0 && (
          <li className="px-3 py-10 text-center text-[13px] text-subtle">
            Nothing matches “{q.trim()}”.
          </li>
        )}
      </ul>
    </div>
  );
}
