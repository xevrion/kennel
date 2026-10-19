"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { KeyButton } from "@/components/restart/key-button";
import { useShown } from "@/components/restart/use-shown";
import { useTimeline } from "@/components/restart/use-timeline";
import "@/components/needs/stack.css";
import { AppWindow } from "@/components/ui/app-window";
import { Callout } from "@/components/ui/callout";
import { AgentGlyph, StatusMark, type Agent, type Status } from "@/components/ui/marks";
import { lookedAt, useFirstLook } from "@/lib/use-first-look";
import { centerOf, wall } from "@/lib/wall";

// 05 Needs you: kennel's notifications, as they arrive. Each card says which
// tab finished or is waiting on you; the strip of the sidebar beside them
// shows the same marks. alt+u (here and in the app) jumps to the tab that has
// waited longest: its card comes to the front, its row lights, and the page's
// wall sends a ring out from it. A moment later you have answered it, and it
// goes back to work.
//
// The stream only runs while a tab is working, so it comes to rest on its
// own: once every tab has finished or is waiting, nothing ticks until you
// answer one.

type Row = { name: string; agent: Agent; status: Status; since: number; path: string };
type Note = { id: number; tab: number; status: "waiting" | "running"; text: string; at: number };

// Seconds on the story's clock; each new card moves it on 45 s, so the
// times on the cards read like a real afternoon ("now", "2m", "4m").
const T0 = 300;
const STEP = 45;
const EVERY = 2400;

const ROWS: Row[] = [
  { name: "rate limiter", agent: "codex", status: "waiting", since: T0 - 250, path: "main ~/Coding/api" },
  { name: "fix login 500", agent: "claude", status: "running", since: 0, path: "main ~/Coding/api" },
  { name: "hero copy", agent: "claude", status: "waiting", since: T0 - 70, path: "main ~/Coding/site" },
  { name: "ws leak", agent: "claude", status: "working", since: 0, path: "fix-ws ~/Coding/realtime" },
  { name: "release notes", agent: "codex", status: "working", since: 0, path: "~/Coding/kennel" },
];

// What each tab says next, in turn.
const SAYS: { status: Note["status"]; text: string }[][] = [
  [
    { status: "running", text: "Added a limit of 10 a minute to /login" },
    { status: "waiting", text: "“Use the same limit for /signup?”" },
  ],
  [{ status: "waiting", text: "“Should a stale cookie sign you out?”" }],
  [
    { status: "running", text: "Wrote three headlines in hero.tsx" },
    { status: "waiting", text: "“Which headline should I use?”" },
  ],
  [
    { status: "waiting", text: "“Run the load test now?”" },
    { status: "running", text: "Sockets now close after 30 s idle" },
  ],
  [
    { status: "running", text: "Wrote the notes for 0.9" },
    { status: "waiting", text: "“Mention the new keys?”" },
  ],
];

const FIRST: Note[] = [
  { id: 3, tab: 2, status: "waiting", text: "“Which headline should I use?”", at: T0 - 70 },
  { id: 2, tab: 1, status: "running", text: "14 tests pass", at: T0 - 130 },
  { id: 1, tab: 0, status: "waiting", text: "“Allow edits to src/routes.rs?”", at: T0 - 250 },
];

const SHOWN = 4;
const CARD = 68; // a card's height
const PEEK = 14; // how much of each card behind shows
const NUDGE = 24; // the same, for a moment, when the stack first shows it opens
const FAN = 82; // a card's step when the stack fans out

function ago(s: number) {
  return s < 60 ? "now" : `${Math.floor(s / 60)}m`;
}

export function ToastStack() {
  const stream = useTimeline();
  const jumpTl = useTimeline();
  const [rows, setRows] = useState(ROWS);
  const [notes, setNotes] = useState(FIRST);
  const [clock, setClock] = useState(T0);
  const [open, setOpen] = useState(false);
  const [canFan, setCanFan] = useState(false);
  const [list, setList] = useState(false);
  const [active, setActive] = useState(-1);
  const [lifted, setLifted] = useState<number | null>(null);
  const [leaving, setLeaving] = useState<number | null>(null);
  // What the line beside the button says after a jump; null for its usual hint.
  const [hint, setHint] = useState<string | null>(null);
  const [heard, setHeard] = useState("");
  // The strip row a card just came from: it brightens once, so the card and
  // its tab read as one event. `n` remounts the light for each new event.
  const [ping, setPing] = useState<{ tab: number; n: number } | null>(null);

  const box = useRef<HTMLDivElement>(null);
  const rowEls = useRef<(HTMLLIElement | null)[]>([]);
  const said = useRef(ROWS.map(() => 0));
  const nextId = useRef(4);
  const turn = useRef(3);
  // Everything the stream decides with, kept current for its timer.
  const live = useRef({ rows, clock, shown: false, open, jumping: false });
  useEffect(() => {
    live.current.rows = rows;
    live.current.clock = clock;
    live.current.open = open;
  });

  // One card every 2.4 s while the stack is on screen, not under the
  // pointer, and some tab is still working.
  const schedule = useCallback(() => {
    const plan = () => {
      stream.clear();
      const l = live.current;
      if (!l.shown || l.open || l.jumping) return;
      if (!l.rows.some((r) => r.status === "working")) return;
      stream.at(EVERY, arrive);
    };
    const arrive = () => {
      const { rows: rs, clock: c } = live.current;
      // The next working tab, in turn.
      let tab = -1;
      for (let k = 1; k <= rs.length; k++) {
        const i = (turn.current + k) % rs.length;
        if (rs[i].status === "working") {
          tab = i;
          break;
        }
      }
      if (tab < 0) return;
      turn.current = tab;
      const lines = SAYS[tab];
      const say = lines[said.current[tab] % lines.length];
      said.current[tab] += 1;
      const at = c + STEP;
      const note: Note = { id: nextId.current++, tab, status: say.status, text: say.text, at };
      const nextRows = rs.map((r, i) => (i === tab ? { ...r, status: say.status, since: at } : r));
      live.current.rows = nextRows;
      live.current.clock = at;
      setClock(at);
      setRows(nextRows);
      setPing({ tab, n: note.id });
      // Finished cards past the stack drop off; waiting ones stay until
      // you answer them.
      setNotes((ns) =>
        [note, ...ns].filter((n, i) => i < SHOWN + 1 || rs[n.tab]?.status === "waiting" || n.tab === tab),
      );
      setHeard(`${rs[tab].name} ${say.status === "waiting" ? "is waiting on you" : "finished"}: ${say.text}`);
      plan();
    };
    plan();
  }, [stream]);

  // ---------- alt+u ----------

  // The tab jumped to and its card, until it has been answered.
  const pending = useRef<{ tab: number; id: number } | null>(null);
  const leavingId = useRef<number | null>(null);

  // Answer the jumped-to tab at once, and drop a card that is on its way
  // out: used before another jump, and when the stack leaves the screen.
  const answerNow = useCallback(() => {
    const p = pending.current;
    const gone = leavingId.current;
    pending.current = null;
    leavingId.current = null;
    jumpTl.clear();
    live.current.jumping = false;
    if (!p && gone === null) return;
    setLifted(null);
    setLeaving(null);
    setNotes((ns) => ns.filter((n) => n.id !== p?.id && n.id !== gone));
    if (p) {
      const next = live.current.rows.map((r, i) => (i === p.tab ? { ...r, status: "working" as Status, since: 0 } : r));
      live.current.rows = next;
      setRows(next);
    }
  }, [jumpTl]);

  const [ref, shown] = useShown<HTMLDivElement>((on) => {
    live.current.shown = on;
    if (on) schedule();
    else {
      stream.clear();
      answerNow();
    }
  });

  const answer = useCallback(
    (tab: number, id: number) => {
      jumpTl.clear();
      pending.current = null;
      leavingId.current = id;
      setLeaving(id);
      setLifted(null);
      setRows((rs) => rs.map((r, i) => (i === tab ? { ...r, status: "working", since: 0 } : r)));
      setPing({ tab, n: -id });
      jumpTl.at(240, () => {
        leavingId.current = null;
        setNotes((ns) => ns.filter((n) => n.id !== id));
        setLeaving(null);
        live.current.jumping = false;
        schedule();
      });
    },
    [jumpTl, schedule],
  );

  const jump = useCallback(() => {
    lookedAt("needs");
    answerNow();
    const rs = live.current.rows;
    let tab = -1;
    rs.forEach((r, i) => {
      if (r.status === "waiting" && (tab < 0 || r.since < rs[tab].since)) tab = i;
    });
    if (tab < 0) {
      setHint("nothing is waiting on you");
      return;
    }
    const note = notes.find((n) => n.tab === tab && n.status === "waiting");
    stream.clear();
    live.current.jumping = true;
    setActive(tab);
    const waited = live.current.clock - rs[tab].since;
    setHint(`${rs[tab].name}, waiting ${waited < 60 ? "under a minute" : ago(waited)}`);
    pending.current = { tab, id: note ? note.id : -1 };
    if (note) {
      // Its card comes to the front of the stack.
      setNotes((ns) => [note, ...ns.filter((n) => n.id !== note.id)]);
      setLifted(note.id);
    }
    const row = rowEls.current[tab];
    if (row) wall({ type: "wake", ...centerOf(row) });
    // A moment later you have answered it, and it goes back to work.
    jumpTl.clear();
    jumpTl.at(1700, () => {
      pending.current = null;
      if (note) answer(tab, note.id);
      else {
        setRows((r2) => r2.map((r, i) => (i === tab ? { ...r, status: "working", since: 0 } : r)));
        live.current.jumping = false;
        schedule();
      }
    });
  }, [notes, stream, jumpTl, answer, answerNow, schedule]);

  // alt+u: the page's keys (components/page-keys.tsx) scroll here and send
  // kennel:needs; this makes the jump itself, once the stack is on screen.
  const jumpRef = useRef(jump);
  useEffect(() => {
    jumpRef.current = jump;
  });
  useEffect(() => {
    let wait = 0;
    const onKey = () => {
      window.clearTimeout(wait);
      if (live.current.shown) return jumpRef.current();
      // Let the scroll arrive first, so the ring starts from the row.
      const go = () => {
        window.removeEventListener("scrollend", go);
        window.clearTimeout(wait);
        jumpRef.current();
      };
      window.addEventListener("scrollend", go, { once: true });
      wait = window.setTimeout(go, 900);
    };
    window.addEventListener("kennel:needs", onKey);
    return () => {
      window.removeEventListener("kennel:needs", onKey);
      window.clearTimeout(wait);
    };
  }, []);

  // The fan needs a pointer that hovers and room beside the strip. Without
  // either (a phone, a narrow window) the stack stays open as a list, the
  // way a phone shows its own notifications, so every card can be read
  // without a hover. stack.css gives the list its fixed height to match.
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const mq = window.matchMedia("(hover: hover) and (pointer: fine)");
    const check = () => {
      setCanFan(mq.matches && el.clientWidth >= 560);
      setList(!mq.matches || el.clientWidth < 560);
    };
    const ro = new ResizeObserver(check);
    ro.observe(el);
    mq.addEventListener("change", check);
    return () => {
      ro.disconnect();
      mq.removeEventListener("change", check);
    };
  }, []);

  // With a mouse: "hover me" by the stack until it is first fanned, and
  // the first time it is well in view the folded cards part a little
  // (14 to 24px apart, then back), a hint that the stack opens.
  const [fresh, setFresh] = useState(true);
  const [peek, setPeek] = useState(false);
  const peekTl = useTimeline();
  const canFanRef = useRef(canFan);
  useEffect(() => {
    canFanRef.current = canFan;
  });
  useFirstLook(box, "needs", () => {
    if (!canFanRef.current || live.current.open) return;
    setPeek(true);
    peekTl.at(620, () => setPeek(false));
  });

  const setFan = (on: boolean) => {
    if (on) {
      lookedAt("needs");
      setFresh(false);
      peekTl.clear();
      setPeek(false);
    }
    live.current.open = on;
    setOpen(on);
    if (on) stream.clear();
    else schedule();
  };
  // Fanned out by a hover (or focus), over the button, which steps aside.
  const hovered = open && canFan;
  const fanned = list || hovered;
  const inbox = notes.filter((n) => n.id !== leaving).length;
  // A card on its way out no longer holds its place: the ones behind it
  // close up while it lifts away.
  const out = notes.findIndex((n) => n.id === leaving);

  return (
    <div ref={ref} data-live={shown ? "on" : "off"}>
      <div ref={box} className="needs">
        <div className="needs-layout">
          <AppWindow className="min-w-0" bodyClassName="bg-app-side font-term">
            <div className="flex h-9 items-center justify-between border-b border-app-line px-3.5 text-[11.5px]">
              <span className="font-semibold text-app-fg">kennel</span>
              <span className="text-app-muted tabular-nums">
                {rows.filter((r) => r.status === "waiting").length} waiting
              </span>
            </div>
            <ul className="space-y-px p-1.5">
              {rows.map((r, i) => (
                <li
                  key={r.name}
                  ref={(el) => {
                    rowEls.current[i] = el;
                  }}
                  className="needs-row"
                  data-active={active === i}
                  data-waiting={r.status === "waiting"}
                >
                  {ping?.tab === i && <span key={ping.n} aria-hidden className="needs-ping" />}
                  <span aria-hidden className="needs-bar" />
                  <span className="mt-[3px] self-start">
                    <StatusMark status={r.status} />
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="flex items-center gap-2 text-[11.5px] leading-4">
                      <span className={`min-w-0 flex-1 truncate ${active === i ? "text-app-fg" : "text-app-fg/85"}`}>
                        {r.name}
                      </span>
                      <AgentGlyph agent={r.agent} className="size-3 text-app-muted/60" />
                    </span>
                    <span className="flex items-center gap-2 text-[10.5px] leading-4 text-app-muted">
                      <span className="min-w-0 flex-1 truncate">{r.path}</span>
                      {r.status === "waiting" && (
                        <span className="flex-none tabular-nums">waiting {ago(clock - r.since)}</span>
                      )}
                    </span>
                  </span>
                </li>
              ))}
            </ul>
            <div className="flex h-9 items-center justify-between border-t border-app-line px-3.5 text-[10.5px] text-app-muted">
              <span className="inline-flex h-5 items-center gap-[1ch] rounded-[6px] bg-white/[0.05] px-2 text-app-fg shadow-[inset_0_0_0_1px_var(--app-line)] tabular-nums">
                inbox
                <span key={inbox} className="needs-count">
                  {inbox}
                </span>
              </span>
              <span className="inline-flex gap-[3px]" aria-hidden>
                <span className="rounded-[4px] px-1 leading-4 shadow-[inset_0_0_0_1px_var(--app-line)]">alt</span>
                <span className="rounded-[4px] px-1 leading-4 shadow-[inset_0_0_0_1px_var(--app-line)]">i</span>
              </span>
            </div>
          </AppWindow>

          <div className="needs-side" data-open={hovered}>
          <div className="needs-stack-area">
            {canFan && (
              <Callout dir="down-left" shown={fresh} style={{ left: 64, top: -6 }}>
                hover me
              </Callout>
            )}
            <div
              data-stack
              className="needs-hit"
              style={{
                height: list
                  ? (SHOWN - 1) * FAN + CARD
                  : (Math.max(1, Math.min(notes.length, SHOWN)) - 1) * (fanned ? FAN : PEEK - CARD * 0.05) + CARD,
              }}
              tabIndex={0}
              aria-label="kennel notifications, newest first"
              onPointerEnter={(e) => e.pointerType === "mouse" && setFan(true)}
              onPointerLeave={() => setFan(false)}
              onFocus={() => setFan(true)}
              onBlur={() => setFan(false)}
            >
              <ul className="needs-cards" data-open={fanned}>
                {notes.map((n, k) => {
                  const i = out >= 0 && k > out ? k - 1 : k;
                  const gone = i >= SHOWN;
                  const isLeaving = n.id === leaving;
                  const isLifted = n.id === lifted;
                  // Past the last place of the list a card slips down a
                  // little and fades, instead of travelling on out of it.
                  const y = isLeaving
                    ? -18
                    : fanned
                      ? (gone ? (SHOWN - 1) * FAN + 20 : i * FAN)
                      : gone
                        ? (SHOWN - 1) * (peek ? NUDGE : PEEK)
                        : i * (peek ? NUDGE : PEEK);
                  const sc = isLeaving || (fanned && !gone) ? 1 : fanned ? 0.97 : gone ? 0.85 : 1 - i * 0.05;
                  const o = isLeaving || gone ? 0 : 1;
                  return (
                    <li
                      key={n.id}
                      className="needs-card"
                      data-open={hovered}
                      data-lifted={isLifted}
                      data-leaving={isLeaving}
                      aria-hidden={gone || undefined}
                      style={
                        {
                          "--y": `${y - (isLifted && !fanned ? 6 : 0)}px`,
                          "--s": sc,
                          "--o": o,
                          // A card that has faded out never sits over the
                          // button under the list.
                          pointerEvents: gone || isLeaving ? "none" : undefined,
                          zIndex: isLeaving ? 21 : 20 - i,
                        } as React.CSSProperties
                      }
                    >
                      <div className="needs-inner" style={{ opacity: (i === 0 && !isLeaving) || fanned ? 1 : 0 }}>
                        <p className="flex items-center gap-2.5">
                          {n.status === "waiting" ? (
                            <StatusMark key={isLifted ? `h${n.id}` : n.id} status="waiting" halo={isLifted} label={false} />
                          ) : (
                            // Finished: the running dot, in lamplight as the
                            // page draws it (pilot green stays inside the app).
                            <StatusMark status="running" tone="page" label={false} />
                          )}
                          <span className="min-w-0 flex-1 truncate font-sans text-[14px] leading-5 font-medium text-chalk">
                            {rows[n.tab].name}
                            <span className="sr-only">
                              {n.status === "waiting" ? " is waiting on you" : " finished"}
                            </span>
                          </span>
                          <span className="t-label flex-none text-smoke tabular-nums">{ago(clock - n.at)}</span>
                        </p>
                        <p className="truncate pl-[20px] text-[13.5px] leading-[18px] text-ash">{n.text}</p>
                      </div>
                    </li>
                  );
                })}
              </ul>
            </div>
          </div>
          {/* Under the stack, and out of the way while it fans over them. */}
          <div className="needs-controls">
            <KeyButton labels={["jump to the one waiting longest"]} keys="alt+u" onClick={jump} />
            {/* 20px leading keeps the column a whole number of pixels tall,
                so the centred stack lands on whole pixels. */}
            <span className="t-small grid leading-5 text-smoke" aria-live="polite">
              <span key={hint ?? "usual"} className="needs-hint [grid-area:1/1]">
                {hint ?? (canFan ? "hover the stack to read every card" : "the inbox keeps what you missed")}
              </span>
            </span>
          </div>
          </div>
        </div>
      </div>
      <p className="sr-only" aria-live="polite">
        {heard}
      </p>
    </div>
  );
}
