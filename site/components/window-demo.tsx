"use client";

import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { motion, useScroll, useTransform } from "motion/react";
import { AppWindow, Island } from "@/components/ui/app-window";
import { useSeen, useVisible, usePrefersReducedMotion } from "@/lib/use-visible";
import { matchSessions, tabFromSession, TABS, type DiskSession, type TabDef } from "./hero/data";
import {
  AsleepPane,
  FakePointer,
  FolderRow,
  PaneHeader,
  Picker,
  Row,
  SidebarFooter,
  SidebarHeader,
  Terminal,
  Toasts,
  UsageMeter,
  UsagePopover,
  type PointerState,
  type TabState,
  type Toast,
} from "./hero/parts";
import css from "./hero/styles";

// The hero's window: a live copy of kennel, drawn as the app is now, that
// plays a short session on its own while it is on screen. A tab works,
// then waits on you; a pointer opens it, you answer and it works again; the
// pointer wakes a sleeping tab into its exact session, and the one you left
// finishes with a pip on its row; idle tabs go to sleep with a toast; alt+g
// opens the session picker and alt+l the usage popover. Hover or focus a
// tab and the script stops so you can use it; it starts over 4 s after you
// leave it alone.

const W = 980; // design width when the window has to be scaled down
const H = 580;
const SIDEBAR = 284;

type PickerState = { open: boolean; q: string; hi: number; user: boolean };
type UsageState = { open: boolean; user: boolean };
type State = {
  extra: TabDef | null;
  tabs: Record<string, TabState>;
  active: string;
  picker: PickerState;
  usage: UsageState;
  toasts: Toast[];
  keysLit: boolean;
};

const CLOSED: PickerState = { open: false, q: "", hi: 0, user: false };
const SHUT: UsageState = { open: false, user: false };

// Illustrative: how long each tab has worked. A turn under a minute old
// shows no timer, and a tab waiting on you under a minute says "Waiting".
const TIMERS: Record<string, string> = { login: "4m" };

// The working tab's lines already on screen when the page loads (what it
// did before you looked); the rest stream in.
const HISTORY = 8;

function initial(stream: boolean): State {
  const tabs: Record<string, TabState> = {};
  for (const t of TABS) {
    const shown = t.id === "login" && stream ? HISTORY : t.id === "hero" ? 9 : t.lines.length;
    tabs[t.id] = { status: t.status, mb: t.status === "asleep" ? 0 : t.mb, shown, resumed: false, draft: "" };
  }
  return { extra: null, tabs, active: "login", picker: CLOSED, usage: SHUT, toasts: [], keysLit: false };
}

type Fit = { mode: "full" | "scaled" | "narrow"; k: number };

function later(bucket: React.RefObject<number[]>, ms: number, fn: () => void) {
  bucket.current.push(window.setTimeout(fn, ms));
}
function clear(bucket: React.RefObject<number[]>) {
  bucket.current.forEach(clearTimeout);
  bucket.current = [];
}

const COPIED: Toast = { id: "copied", icon: "copy", text: "Copied Claude's last answer, 12 lines" };
const SLEPT: Toast = { id: "slept", icon: "sleep", text: "Slept 1 idle tab.", more: "Freed 241 MB.", action: "Wake It" };

export function WindowDemo() {
  const reduce = usePrefersReducedMotion();
  const [state, setState] = useState<State>(() => initial(true));
  const [pointer, setPointer] = useState<PointerState>({ x: 600, y: 300, on: false, clicks: 0, jump: true });
  const [dip, setDip] = useState(false);
  const [fit, setFit] = useState<Fit>({ mode: "full", k: 1 });
  const [lg, setLg] = useState(false);

  const outer = useRef<HTMLDivElement>(null);
  const frame = useRef<HTMLDivElement>(null);
  const pane = useRef<HTMLElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const rows = useRef<Record<string, HTMLButtonElement | null>>({});
  const opener = useRef<HTMLElement | null>(null);
  const [liveRef, on] = useVisible<HTMLDivElement>("0px");
  const [seenRef, seen] = useSeen<HTMLDivElement>();

  // Timers live here, in three buckets: the script's steps, the effects of
  // actions (a tab streaming its lines, memory counting down), and the
  // wait before the script starts again.
  const sTimers = useRef<number[]>([]);
  const uTimers = useRef<number[]>([]);
  const resumeTimer = useRef(0);
  const holding = useRef(false);
  const inside = useRef({ hover: false, focus: false });
  const started = useRef(false);
  const flags = useRef({ reduce, narrow: false, on: false, userPicker: false, userUsage: false, active: "login" });
  flags.current.reduce = reduce;
  flags.current.narrow = fit.mode === "narrow";
  flags.current.on = on;
  flags.current.userPicker = state.picker.open && state.picker.user;
  flags.current.userUsage = state.usage.open && state.usage.user;
  flags.current.active = state.active;

  const defs = state.extra ? [...TABS, state.extra] : TABS;
  const defOf = useCallback(
    (id: string) => (state.extra?.id === id ? state.extra : TABS.find((t) => t.id === id)) as TabDef,
    [state.extra],
  );

  // ---------- fit: full width, scaled from a fixed design, or stacked on a phone ----------

  useLayoutEffect(() => {
    const el = outer.current;
    if (!el) return;
    const mq = window.matchMedia("(min-width: 1024px)");
    const measure = () => {
      const w = el.clientWidth;
      const vw = window.innerWidth;
      setLg(mq.matches);
      if (vw < 640) setFit({ mode: "narrow", k: 1 });
      else if (w >= W) setFit({ mode: "full", k: 1 });
      else setFit({ mode: "scaled", k: w / W });
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  // ---------- geometry, in the frame's own (unscaled) pixels ----------

  const rel = useCallback((el: Element) => {
    const f = frame.current!;
    const fr = f.getBoundingClientRect();
    const r = el.getBoundingClientRect();
    const k = fr.width / (f.offsetWidth || 1);
    return { x: (r.left - fr.left) / k, y: (r.top - fr.top) / k, w: r.width / k, h: r.height / k };
  }, []);

  // ---------- actions ----------

  const patch = useCallback((id: string, p: Partial<TabState>) => {
    setState((s) => ({ ...s, tabs: { ...s.tabs, [id]: { ...s.tabs[id], ...p } } }));
  }, []);

  // Opening a tab marks its finished turn seen.
  const select = useCallback(
    (id: string) =>
      setState((s) =>
        s.active === id && !s.tabs[id]?.unseen ? s : { ...s, active: id, tabs: { ...s.tabs, [id]: { ...s.tabs[id], unseen: false } } },
      ),
    [],
  );

  // A turn ends: running again, with a pip on its row if you are elsewhere.
  const finish = useCallback((id: string) => {
    setState((s) => ({
      ...s,
      tabs: { ...s.tabs, [id]: { ...s.tabs[id], status: "running", unseen: s.active !== id } },
    }));
  }, []);

  const toast = useCallback((t: Toast) => setState((s) => ({ ...s, toasts: [...s.toasts.filter((x) => x.id !== t.id), t].slice(-4) })), []);
  const clearToasts = useCallback(() => setState((s) => (s.toasts.length ? { ...s, toasts: [] } : s)), []);

  // Stream a tab's lines in, one every 150-350 ms.
  const stream = useCallback(
    (id: string, from: number, to: number, gaps: number[], start = 0) => {
      let t = start;
      for (let n = from + 1; n <= to; n++) {
        t += gaps[(n - from - 1) % gaps.length];
        later(uTimers, t, () => patch(id, { shown: n }));
      }
      return t;
    },
    [patch],
  );

  // Wake a sleeping tab into its exact session: the resume command, then
  // what it had on screen, then it settles.
  const wake = useCallback(
    (def: TabDef) => {
      if (flags.current.reduce) {
        patch(def.id, { status: def.wakesTo, resumed: true, shown: def.lines.length, mb: def.mb });
        return;
      }
      patch(def.id, { status: "working", resumed: true, shown: 0, mb: def.mb });
      const end = stream(def.id, 0, def.lines.length, [150, 170, 140, 190], 220);
      later(uTimers, end + 380, () => patch(def.id, { status: def.wakesTo }));
    },
    [patch, stream],
  );

  // Put a tab to sleep: its name goes quiet and its memory is given back.
  const sleep = useCallback((id: string) => patch(id, { status: "asleep", mb: 0 }), [patch]);

  const pointAt = useCallback(
    (id: string, glide = true) => {
      const el = rows.current[id];
      if (!el || !frame.current) return;
      const r = rel(el);
      setPointer((p) => ({ ...p, x: r.x + Math.min(132, r.w * 0.5), y: r.y + r.h / 2, jump: !glide }));
    },
    [rel],
  );

  const showPointer = useCallback(() => {
    const p = pane.current && frame.current && !flags.current.narrow ? rel(pane.current) : null;
    setPointer((s) => ({
      ...s,
      x: p ? p.x + p.w * 0.42 : 200,
      y: p ? p.y + p.h * 0.6 : 360,
      jump: true,
      on: true,
    }));
  }, [rel]);

  const hidePointer = useCallback(() => setPointer((p) => ({ ...p, on: false })), []);
  const click = useCallback(() => setPointer((p) => ({ ...p, clicks: p.clicks + 1, jump: false })), []);

  const setPicker = useCallback((p: Partial<PickerState>) => setState((s) => ({ ...s, picker: { ...s.picker, ...p } })), []);
  const setUsage = useCallback((u: Partial<UsageState>) => setState((s) => ({ ...s, usage: { ...s.usage, ...u } })), []);

  // ---------- the script ----------

  const play = useCallback(() => {
    clear(sTimers);
    const at = (ms: number, fn: () => void) => later(sTimers, ms, fn);
    const { reduce: rm, narrow } = flags.current;
    const login = TABS[0];
    const hero = TABS[2];
    const dark = TABS[3];
    const notes = TABS[4];

    const asks = hero.waitAt ?? hero.lines.length;

    if (rm) {
      // Reduced motion: no pointer, no streaming; the state changes every
      // 3 s with a short cross-fade.
      at(3000, () => {
        patch(hero.id, { status: "waiting", shown: asks });
        select(hero.id);
      });
      at(6000, () => {
        patch(hero.id, { status: "running", shown: hero.lines.length });
        select(dark.id);
        wake(dark);
      });
      at(9000, () => {
        sleep(notes.id);
        toast(SLEPT);
      });
      at(12000, () => {
        clearToasts();
        if (!narrow) setState((s) => ({ ...s, keysLit: true, picker: { open: true, q: "auth", hi: 1, user: false } }));
        else setUsage({ open: true, user: false });
      });
      at(15000, () => setState((s) => ({ ...s, keysLit: false, picker: CLOSED, usage: SHUT })));
      at(18000, () => restartRef.current());
      return;
    }

    // 1. The working tab streams its lines.
    stream(login.id, HISTORY, login.lines.length, [260, 300, 200, 320, 260, 220, 300, 240], 200);
    // 2. Another tab finishes and waits on you: amber ring, warm wash.
    at(2400, () => patch(hero.id, { status: "waiting", shown: asks }));
    // 3. A pointer goes over and opens it.
    at(2900, showPointer);
    at(3000, () => pointAt(hero.id));
    at(3640, () => {
      click();
      select(hero.id);
    });
    // 4. You answer, and it gets back to work; it finishes once you have
    // moved on, so its row gets the pip of a turn you haven't seen.
    at(4080, () => patch(hero.id, { draft: "1" }));
    at(4440, () => {
      patch(hero.id, { draft: "", status: "working", shown: asks + 1 });
      const end = stream(hero.id, asks + 1, hero.lines.length, [520, 360, 300, 320]);
      later(uTimers, end + 420, () => finish(hero.id));
    });
    // 5. Then the pointer wakes a sleeping tab into the same session.
    at(5000, () => pointAt(dark.id));
    at(5640, () => {
      click();
      select(dark.id);
      wake(dark);
    });
    at(6300, hidePointer);
    // 6. You copy its answer, then alt+shift+z sleeps the idle tabs: the
    // toasts stack, the newest in front.
    at(6600, () => toast(COPIED));
    at(7300, () => {
      sleep(notes.id);
      toast(SLEPT);
    });
    at(9400, clearToasts);
    // 7. alt+g: the picker comes up over the dimmed window and finds "auth".
    // (A phone's window has no room for the palette, so its loop shows the
    // usage popover only.)
    if (!narrow) {
      at(9500, () => setState((s) => ({ ...s, keysLit: true })));
      at(9600, () => setPicker({ open: true, q: "", hi: 0, user: false }));
      "auth".split("").forEach((_, i) => at(9850 + i * 90, () => setPicker({ q: "auth".slice(0, i + 1), hi: 0 })));
      at(10400, () => setPicker({ hi: 1 }));
      at(11200, () => setState((s) => ({ ...s, keysLit: false, picker: { ...s.picker, open: false } })));
    }
    // 8. alt+l: the usage popover, one line per limit.
    const u = narrow ? 9800 : 11700;
    at(u, () => setUsage({ open: true, user: false }));
    at(u + 2400, () => setUsage({ open: false }));
    at(u + 3000, () => restartRef.current());
  }, [clearToasts, click, finish, hidePointer, patch, pointAt, select, setPicker, setUsage, showPointer, sleep, stream, toast, wake]);

  // Start over: fade the window's contents out, reset, fade in, play.
  const restart = useCallback(() => {
    clear(sTimers);
    clear(uTimers);
    hidePointer();
    setDip(true);
    later(uTimers, 240, () => {
      setState(initial(!flags.current.reduce));
      setPointer((p) => ({ ...p, on: false, clicks: 0, jump: true }));
      setDip(false);
      play();
    });
  }, [hidePointer, play]);
  const restartRef = useRef(restart);
  useEffect(() => {
    restartRef.current = restart;
  });

  // Run only while on screen and nobody is using the window.
  useEffect(() => {
    if (!on) {
      clear(sTimers);
      hidePointer();
      return;
    }
    if (holding.current) return;
    if (!started.current) {
      started.current = true;
      if (flags.current.reduce) setState(initial(false));
      play();
    } else restartRef.current();
  }, [on, play, hidePointer]);

  // Reduced motion changes after the first frame (it's read on mount).
  useEffect(() => {
    if (!started.current) return;
    restartRef.current();
  }, [reduce]);

  useEffect(
    () => () => {
      clear(sTimers);
      clear(uTimers);
      clearTimeout(resumeTimer.current);
    },
    [],
  );

  // ---------- hands on ----------

  const scheduleResume = useCallback(() => {
    clearTimeout(resumeTimer.current);
    resumeTimer.current = window.setTimeout(function check() {
      const { hover, focus } = inside.current;
      if (hover || focus || flags.current.userPicker || flags.current.userUsage) {
        resumeTimer.current = window.setTimeout(check, 4000);
        return;
      }
      holding.current = false;
      if (flags.current.on) restartRef.current();
    }, 4000);
  }, []);

  const hold = useCallback(() => {
    holding.current = true;
    clear(sTimers);
    hidePointer();
    setState((s) => ({
      ...s,
      keysLit: false,
      picker: s.picker.open && !s.picker.user ? CLOSED : s.picker,
      usage: s.usage.open && !s.usage.user ? SHUT : s.usage,
      toasts: [],
    }));
    scheduleResume();
  }, [hidePointer, scheduleResume]);

  const openTab = useCallback(
    (def: TabDef) => {
      hold();
      select(def.id);
      if (state.tabs[def.id]?.status === "asleep") wake(def);
    },
    [hold, select, state.tabs, wake],
  );

  const openPicker = useCallback(() => {
    if (flags.current.narrow) return false;
    hold();
    const a = document.activeElement;
    opener.current = a instanceof HTMLElement && a !== document.body ? a : null;
    setState((s) => ({ ...s, keysLit: true, usage: SHUT, picker: { open: true, q: "", hi: 0, user: true } }));
    return true;
  }, [hold]);

  const closePicker = useCallback(
    (restore = true) => {
      setState((s) => ({ ...s, keysLit: false, picker: { ...s.picker, open: false, user: false } }));
      const back = opener.current;
      opener.current = null;
      if (restore && back && document.contains(back)) back.focus({ preventScroll: true });
      scheduleResume();
    },
    [scheduleResume],
  );

  // The header's count opens the usage popover, and closes it again.
  const toggleUsage = useCallback(() => {
    const open = !flags.current.userUsage;
    hold();
    setState((s) => ({ ...s, picker: CLOSED, usage: open ? { open: true, user: true } : SHUT }));
  }, [hold]);

  // esc closes the usage popover you opened.
  useEffect(() => {
    if (!state.usage.user) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        setUsage({ open: false, user: false });
        scheduleResume();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [state.usage.user, setUsage, scheduleResume]);

  const pick = useCallback(
    (s: DiskSession) => {
      closePicker(false);
      if (s.tab) {
        const def = defOf(s.tab);
        select(def.id);
        if (state.tabs[def.id]?.status === "asleep") wake(def);
        rows.current[def.id]?.focus({ preventScroll: true });
        return;
      }
      const def = tabFromSession(s);
      setState((st) => ({
        ...st,
        extra: def,
        active: def.id,
        tabs: { ...st.tabs, [def.id]: { status: "asleep", mb: 0, shown: 0, resumed: false } },
      }));
      later(uTimers, 30, () => {
        wake(def);
        rows.current[def.id]?.focus({ preventScroll: true });
      });
    },
    [closePicker, defOf, select, state.tabs, wake],
  );

  // Focus the picker's field when you open it.
  useEffect(() => {
    if (state.picker.open && state.picker.user) input.current?.focus({ preventScroll: true });
  }, [state.picker.open, state.picker.user]);

  // alt+g from the page (components/page-keys.tsx): open the picker here
  // when this window is on screen and has room to show it.
  useEffect(() => {
    const onPicker = (e: Event) => {
      if (!flags.current.on || flags.current.narrow) return;
      e.preventDefault();
      // The same key closes it again, as in the app.
      if (flags.current.userPicker) return closePicker();
      openPicker();
      // From the top of the page the window only peeks in under the fold,
      // so the picker would open out of sight: bring the window up first,
      // at once (a key never waits on a scroll).
      const r = outer.current?.getBoundingClientRect();
      if (r && r.top + 420 > window.innerHeight) {
        window.scrollBy({ top: r.top - 80, behavior: "instant" });
      }
    };
    window.addEventListener("kennel:picker", onPicker);
    return () => window.removeEventListener("kennel:picker", onPicker);
  }, [openPicker, closePicker]);

  const onPickerKey = (e: React.KeyboardEvent<HTMLInputElement>) => {
    const list = matchSessions(state.picker.q);
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      closePicker();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!list.length) return;
      const d = e.key === "ArrowDown" ? 1 : -1;
      setPicker({ hi: (state.picker.hi + d + list.length) % list.length });
    } else if (e.key === "Enter") {
      e.preventDefault();
      const s = list[state.picker.hi];
      if (s) pick(s);
    }
  };

  // ---------- scroll-linked settle (lg and up) ----------

  const { scrollY } = useScroll();
  // A lift only, in whole pixels, and no transform at all once it rests: a
  // scaled or half-pixel layer paints every 1 px line and the terminal text
  // soft, and this window is the first thing people look at closely.
  const settle = useTransform(scrollY, (v) => {
    const p = Math.min(1, Math.max(0, v / 280));
    const y = Math.round(40 * (1 - p) * (1 - p));
    return y === 0 ? "none" : `translate3d(0, ${y}px, 0)`;
  });
  const settleOn = lg && !reduce && fit.mode === "full";

  // ---------- render ----------

  const active = defOf(state.active);
  const ast = state.tabs[active.id];
  const statuses = defs.map((d) => state.tabs[d.id]?.status);
  const awake = statuses.filter((s) => s !== "asleep").length;
  const waiting = statuses.filter((s) => s === "waiting").length;
  const working = statuses.filter((s) => s === "working").length;
  const narrow = fit.mode === "narrow";
  // The logo before a name: on the rows that run something other than most
  // tabs do, and once more than a third of the rows show one, an empty
  // column of its width on the rest, so every name starts on one edge.
  const runs = new Map<string, number>();
  for (const d of defs) runs.set(d.agent, (runs.get(d.agent) ?? 0) + 1);
  const usual = [...runs.entries()].reduce((a, b) => (b[1] > a[1] ? b : a))[0];
  const marked = defs.filter((d) => d.agent !== usual).length;
  const leadOf = (d: TabDef) => (runs.size < 2 ? null : d.agent !== usual ? "logo" : marked * 3 > defs.length ? "room" : null);
  // The inbox shows in the header while something in it is new.
  const inbox = defs.some((d) => state.tabs[d.id]?.unseen || state.tabs[d.id]?.status === "waiting");
  const groups: { folder: string; tabs: TabDef[] }[] = [
    { folder: "api", tabs: defs.filter((d) => d.folder === "api") },
    { folder: "site", tabs: defs.filter((d) => d.folder === "site") },
    { folder: "", tabs: defs.filter((d) => d.folder === "") },
  ];
  let n = 1;

  const rowsEl = groups.map((g, gi) => (
    // 10 px more between groups, as the app's list leaves.
    <div key={g.folder || "loose"} className={gi ? "mt-2.5" : ""}>
      {g.folder && <FolderRow name={g.folder} count={g.tabs.length} n={n++} />}
      <div className="space-y-0.5">
        {g.tabs.map((def) => {
          const st = state.tabs[def.id];
          const timer = st.status === "waiting" ? "Waiting" : st.status === "working" ? TIMERS[def.id] : undefined;
          return (
            <Row
              key={def.id}
              ref={(el) => {
                rows.current[def.id] = el;
              }}
              def={def}
              st={st}
              selected={def.id === state.active}
              indent={!!g.folder}
              n={n++}
              added={def.id === state.extra?.id}
              lead={leadOf(def)}
              timer={timer}
              tall={narrow}
              onHover={() => {
                hold();
                select(def.id);
              }}
              onLeave={scheduleResume}
              onFocus={() => {
                hold();
                select(def.id);
              }}
              onClick={() => openTab(def)}
            />
          );
        })}
      </div>
    </div>
  ));

  const sidebar = (
    <aside className={`relative flex flex-col ${narrow ? "w-full" : "flex-none"}`} style={narrow ? undefined : { width: SIDEBAR }} aria-label="tabs">
      <SidebarHeader
        waiting={waiting}
        working={working}
        awake={awake}
        compact={narrow}
        countLit={state.usage.open}
        inbox={inbox}
        onCount={toggleUsage}
      />
      <nav className="flex-1 overflow-hidden pt-1 pr-2.5 pb-2 pl-2">{rowsEl}</nav>
      {/* The footer's field and buttons are keys and a mouse's; a phone has
          neither, and the room goes to the pane instead. */}
      <UsageMeter lit={state.usage.open} onOpen={toggleUsage} />
      {!narrow && <SidebarFooter lit={state.keysLit} onJump={() => openPicker()} />}
      {narrow && <div className="h-1.5 flex-none" />}
      {/* The popover rises from the meter, over the rows above it. */}
      <UsagePopover open={state.usage.open} bottom={narrow ? 70 : 112} />
      <Toasts toasts={state.toasts} bottom={narrow ? 8 : 54} />
    </aside>
  );

  // On a phone the pane sits under the sidebar at a fixed height, so the
  // window never changes size as tabs wake, work and sleep, and the resume
  // line a woken tab prints (the whole point) is right under your thumb.
  const swap = reduce ? css.fadeIn : css.swap;
  const paneEl = (
    <Island
      ref={pane}
      className={`flex flex-col ${narrow ? "mx-1.5 mb-1.5 h-[248px] flex-none" : "my-1.5 mr-1.5 flex-1"}`}
      aria-label={`${active.name}, the open tab`}
    >
      <PaneHeader def={active} st={ast} compact={narrow} swap={swap} />
      {ast.status === "asleep" ? (
        <AsleepPane key={`zz-${active.id}`} def={active} compact={narrow} />
      ) : (
        <Terminal key={active.id} def={active} st={ast} live={on} fresh={ast.resumed && ast.shown === 0} reduce={reduce} compact={narrow} />
      )}
    </Island>
  );

  const scaled = fit.mode === "scaled";

  return (
    <div
      ref={(el) => {
        outer.current = el;
        liveRef.current = el;
        seenRef.current = el;
      }}
      data-window
      data-live={on ? "on" : "off"}
      className="relative"
      style={scaled ? { height: H * fit.k } : undefined}
      onPointerEnter={(e) => {
        if (e.pointerType === "mouse") inside.current.hover = true;
      }}
      onPointerLeave={() => {
        inside.current.hover = false;
      }}
      onFocus={() => {
        inside.current.focus = true;
      }}
      onBlur={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node)) inside.current.focus = false;
      }}
    >
      <motion.div style={{ transform: settleOn ? settle : "none" }}>
        <div style={scaled ? { width: W, transform: `scale(${fit.k})`, transformOrigin: "0 0" } : undefined}>
          <div ref={frame} className={`relative isolate ${seen ? css.entered : ""}`}>
            <AppWindow>
              <div data-dip={dip} className={`${css.content} relative flex ${narrow ? "flex-col" : ""}`} style={narrow ? undefined : { height: H }}>
                {sidebar}
                {paneEl}
                {/* Overlays sit on the whole window, over one dim. */}
                <div
                  aria-hidden
                  data-open={state.picker.open}
                  className={`${css.scrim} absolute inset-0 z-[9] rounded-[inherit]`}
                />
                {!narrow && (
                  <Picker
                    open={state.picker.open}
                    q={state.picker.q}
                    hi={state.picker.hi}
                    user={state.picker.user}
                    inputRef={input}
                    onQuery={(q) => setPicker({ q, hi: 0 })}
                    onKey={onPickerKey}
                    onPick={pick}
                    onBlur={() => state.picker.user && closePicker(false)}
                    onHi={(hi) => setPicker({ hi })}
                  />
                )}
              </div>
            </AppWindow>
            {!reduce && <FakePointer {...pointer} />}
          </div>
        </div>
      </motion.div>
    </div>
  );
}
