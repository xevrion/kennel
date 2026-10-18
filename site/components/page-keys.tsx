"use client";

import { useEffect, useState } from "react";
import { Key, Keys } from "./marks";

// The page answers to kennel's own keys, as the app would.
const KEYS: { keys: string; what: string; here?: string }[] = [
  { keys: "alt+g", what: "open any session", here: "searches the wall" },
  { keys: "alt+u", what: "jump to the tab waiting longest", here: "goes to it" },
  { keys: "alt+shift+z", what: "sleep every idle tab", here: "puts the kennel to bed" },
  { keys: "alt+/", what: "every key", here: "this sheet" },
  { keys: "alt+n", what: "new tab, with a worktree on alt+b" },
  { keys: "alt+i", what: "the inbox: what finished or asked" },
  { keys: "alt+l", what: "your plan limits and resets" },
  { keys: "alt+a", what: "queue a message for when the turn ends" },
  { keys: "ctrl+shift+t", what: "bring back the tab you closed" },
];

function go(id: string) {
  document.getElementById(id)?.scrollIntoView({ behavior: "smooth", block: "center" });
}

export function PageKeys() {
  const [open, setOpen] = useState(false);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") return setOpen(false);
      if (!e.altKey || e.ctrlKey || e.metaKey) return;
      // By the key's place, so a Mac's Option layer or another layout
      // still matches.
      const act: Record<string, () => void> = {
        KeyG: () => {
          go("sessions");
          document.getElementById("session-search")?.focus({ preventScroll: true });
        },
        KeyU: () => go("needs"),
        KeyZ: () => {
          if (!e.shiftKey) return;
          go("sleep");
          window.dispatchEvent(new Event("kennel:sleep"));
        },
        Slash: () => setOpen((o) => !o),
      };
      const run = act[e.code];
      if (!run) return;
      e.preventDefault();
      setOpen(false);
      run();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center p-5 transition-[opacity,visibility] duration-200"
      style={{ opacity: open ? 1 : 0, visibility: open ? "visible" : "hidden" }}
      onClick={() => setOpen(false)}
      role="dialog"
      aria-modal="true"
      aria-label="kennel's keys"
      aria-hidden={!open}
    >
      <div className="absolute inset-0 bg-page/70 backdrop-blur-sm" />
      <div
        className="relative w-full max-w-[520px] rounded-2xl bg-base p-2 transition-transform duration-200 ease-(--ease-out) surface"
        style={{ transform: open ? "none" : "scale(0.96)" }}
        onClick={(e) => e.stopPropagation()}
      >
        <p className="px-3 pt-2.5 pb-2 text-[12.5px] text-subtle">
          kennel&rsquo;s keys. The bright ones work on this page too.
        </p>
        <ul>
          {KEYS.map((k) => (
            <li key={k.keys} className="flex items-center gap-3 rounded-lg px-3 py-2">
              <span className={`flex-1 text-[14px] ${k.here ? "text-fg" : "text-subtle"}`}>
                {k.what}
                {k.here && <span className="ml-2 text-[12.5px] text-accent">{k.here}</span>}
              </span>
              <Keys keys={k.keys} />
            </li>
          ))}
        </ul>
        <p className="flex items-center gap-1.5 px-3 pt-2 pb-2 text-[12px] text-subtle">
          <Key>esc</Key> closes. Every key can be changed in keys.json.
        </p>
      </div>
    </div>
  );
}
