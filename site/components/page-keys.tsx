"use client";

import { useEffect, useRef } from "react";
import { Key, Keys } from "@/components/ui/keys";
import "./page-keys.css";

// The page answers to kennel's own keys, as the app would, and alt+/ shows
// them all. Keys act at once (no smooth scroll): a key never waits on an
// animation. `d` (get kennel) belongs to the nav's button.

type Act = "picker" | "needs" | "sleep" | "sheet";

const PAGE: { keys: string; what: string; here: string; act: Act }[] = [
  { keys: "alt+g", what: "open any session", here: "searches them here", act: "picker" },
  { keys: "alt+u", what: "jump to the tab waiting longest", here: "goes to it", act: "needs" },
  { keys: "alt+shift+z", what: "sleep every idle tab", here: "puts the kennel to bed", act: "sleep" },
  { keys: "alt+/", what: "every key", here: "this sheet", act: "sheet" },
];

const APP: { keys: string; what: string }[] = [
  { keys: "alt+n", what: "new tab, with a worktree on alt+b" },
  { keys: "alt+i", what: "the inbox: what finished or asked" },
  { keys: "alt+l", what: "your plan limits and resets" },
  { keys: "alt+a", what: "queue a message for when the turn ends" },
  { keys: "ctrl+shift+t", what: "bring back the tab you closed" },
];

function jump(el: Element | null, block: ScrollLogicalPosition = "start") {
  el?.scrollIntoView({ behavior: "instant", block });
}

// alt+g: the hero's window opens its picker if it is on screen (it cancels
// the event); otherwise go to the session wall and focus its search.
function openSessions() {
  const ev = new Event("kennel:picker", { cancelable: true });
  window.dispatchEvent(ev);
  if (ev.defaultPrevented) return;
  const field = document.getElementById("session-search");
  jump(field, "center");
  field?.focus({ preventScroll: true });
}

export function PageKeys() {
  const sheet = useRef<HTMLDialogElement>(null);
  const panel = useRef<HTMLDivElement>(null);

  const close = () => sheet.current?.open && sheet.current.close();

  const run = (act: Act, taken = false) => {
    if (act === "sheet") {
      const d = sheet.current;
      if (!d) return;
      if (d.open) d.close();
      else {
        d.showModal();
        panel.current?.focus();
      }
      return;
    }
    close();
    if (act === "picker") openSessions();
    if (act === "needs") {
      jump(document.getElementById("needs"));
      // The needs-you demo makes the jump itself once it is on screen.
      window.dispatchEvent(new Event("kennel:needs"));
    }
    if (act === "sleep") {
      jump(document.getElementById("sleep"));
      // The sleep demo listens for this; skip it if the demo already took
      // the key itself.
      if (!taken) window.dispatchEvent(new Event("kennel:sleep"));
    }
  };
  const runRef = useRef(run);
  useEffect(() => {
    runRef.current = run;
  });

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!e.altKey || e.ctrlKey || e.metaKey || e.repeat) return;
      // By the key's place, so a Mac's Option layer or another layout
      // still matches.
      const act: Act | null =
        e.code === "Slash"
          ? "sheet"
          : e.code === "KeyG" && !e.shiftKey
            ? "picker"
            : e.code === "KeyU" && !e.shiftKey
              ? "needs"
              : e.code === "KeyZ" && e.shiftKey
                ? "sleep"
                : null;
      if (!act) return;
      // Something closer (a focused field, a demo's own key) handled it.
      if (e.defaultPrevented && act === "picker") return;
      const taken = e.defaultPrevented;
      e.preventDefault();
      runRef.current(act, taken);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <dialog
      ref={sheet}
      className="kk-sheet w-[min(520px,calc(100vw-32px))]"
      aria-labelledby="kk-title"
      onClick={(e) => e.target === e.currentTarget && close()}
    >
      {/* Focus lands on the sheet itself, not on its first button: opening
          with alt+/ shouldn't greet you with a ring around esc. */}
      <div
        ref={panel}
        tabIndex={-1}
        className="kk-panel panel p-1.5 shadow-[0_0_0_1px_var(--rule-hi),inset_0_1px_0_rgb(255_255_255/0.05),0_40px_100px_-30px_rgb(0_0_0/0.9),0_16px_32px_-16px_rgb(0_0_0/0.6)]"
      >
        <div className="flex h-11 items-center justify-between pr-1.5 pl-3">
          <h2 id="kk-title" className="t-label text-ash">
            kennel&rsquo;s keys
          </h2>
          <button
            type="button"
            onClick={close}
            aria-label="close"
            className="press -m-1 flex items-center rounded-[6px] p-1 text-smoke"
          >
            <Key>esc</Key>
          </button>
        </div>

        <p className="t-label px-3 pt-2 pb-1.5 text-smoke">on this page too</p>
        <ul>
          {PAGE.map((k) => (
            <li key={k.keys}>
              <button
                type="button"
                onClick={() => runRef.current(k.act)}
                className="press focus-inset flex h-10 w-full items-center gap-3 rounded-[6px] px-3 text-left hover:bg-pane"
              >
                <span className="min-w-0 flex-1 truncate text-[14px] text-chalk">{k.what}</span>
                <span className="t-label hidden text-lamp sm:inline">{k.here}</span>
                <Keys keys={k.keys} />
              </button>
            </li>
          ))}
        </ul>

        <div className="-mx-1.5 my-1.5 h-px bg-rule" />
        <p className="t-label px-3 pt-1.5 pb-1.5 text-smoke">in the app</p>
        <ul>
          {APP.map((k) => (
            <li key={k.keys} className="flex h-10 items-center gap-3 px-3">
              <span className="min-w-0 flex-1 truncate text-[14px] text-smoke">{k.what}</span>
              <Keys keys={k.keys} />
            </li>
          ))}
        </ul>

        <p className="t-small -mx-1.5 mt-1.5 border-t border-rule px-[18px] pt-3 pb-2 text-smoke">
          Every key can be changed in keys.json.
        </p>
      </div>
    </dialog>
  );
}
