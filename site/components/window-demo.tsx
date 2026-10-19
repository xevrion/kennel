"use client";

import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { motion, useScroll, useTransform } from "motion/react";
import { Columns2, Ellipsis, FolderPlus, PanelLeft, Plus, Search, Settings } from "lucide-react";
import { AppWindow } from "@/components/ui/app-window";
import { statusLabel } from "@/components/ui/marks";
import { useSeen, useVisible, usePrefersReducedMotion } from "@/lib/use-visible";
import { matchSessions, tabFromSession, TABS, type DiskSession, type TabDef } from "./hero/data";
import {
  AsleepPane,
  FakePointer,
  FolderHead,
  Foot,
  Mark,
  Picker,
  Row,
  Terminal,
  type PointerState,
  type TabState,
} from "./hero/parts";
import css from "./hero/styles";

// The hero's window: a live copy of kennel that plays a short session on
// its own while it is on screen. A tab works, then waits on you; a pointer
// opens it, you answer and it works again; the pointer wakes a sleeping
// tab into its exact session; an idle tab
// goes to sleep and gives its memory back; alt+g opens the session picker.
// Hover or focus a tab and the script stops so you can use it; it starts
// over 4 s after you leave it alone.

const W = 860; // design width when the window has to be scaled down
const H = 560;
const SIDEBAR = 264;

type PickerState = { open: boolean; q: string; hi: number; user: boolean };
type State = {
  extra: TabDef | null;
  tabs: Record<string, TabState>;
  active: string;
  picker: PickerState;
  keysLit: boolean;
};

const CLOSED: PickerState = { open: false, q: "", hi: 0, user: false };

function initial(stream: boolean): State {
  const tabs: Record<string, TabState> = {};
  for (const t of TABS) {
    const shown = t.id === "login" && stream ? 0 : t.id === "hero" ? 5 : t.lines.length;
    tabs[t.id] = { status: t.status, mb: t.status === "asleep" ? 0 : t.mb, shown, resumed: false, draft: "" };
  }
  return { extra: null, tabs, active: "login", picker: CLOSED, keysLit: false };
}

type Fit = { mode: "full" | "scaled" | "narrow"; k: number };

function later(bucket: React.RefObject<number[]>, ms: number, fn: () => void) {
  bucket.current.push(window.setTimeout(fn, ms));
}
function clear(bucket: React.RefObject<number[]>) {
  bucket.current.forEach(clearTimeout);
  bucket.current = [];
}

export function WindowDemo() {
  const reduce = usePrefersReducedMotion();
  const [state, setState] = useState<State>(() => initial(true));
  const [pointer, setPointer] = useState<PointerState>({ x: 600, y: 300, on: false, clicks: 0, jump: true });
  const [dip, setDip] = useState(false);
  const [fit, setFit] = useState<Fit>({ mode: "full", k: 1 });
  const [lg, setLg] = useState(false);
  const [glow, setGlow] = useState<{ x: number; y: number } | null>(null);

  const outer = useRef<HTMLDivElement>(null);
  const frame = useRef<HTMLDivElement>(null);
  const pane = useRef<HTMLDivElement>(null);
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
  const flags = useRef({ reduce, narrow: false, on: false, userPicker: false });
  flags.current.reduce = reduce;
  flags.current.narrow = fit.mode === "narrow";
  flags.current.on = on;
  flags.current.userPicker = state.picker.open && state.picker.user;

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
      if (vw < 520) setFit({ mode: "narrow", k: 1 });
      else if (w >= 940) setFit({ mode: "full", k: 1 });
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

  const select = useCallback((id: string) => setState((s) => (s.active === id ? s : { ...s, active: id })), []);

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

  // Put a tab to sleep: its mark goes hollow and its memory counts down.
  const sleep = useCallback(
    (id: string, from: number) => {
      patch(id, { status: "asleep" });
      if (flags.current.reduce) {
        patch(id, { mb: 0 });
        return;
      }
      const steps = 14;
      for (let i = 1; i <= steps; i++) {
        const p = i / steps;
        const eased = 1 - Math.pow(1 - p, 2);
        later(uTimers, 120 + i * 64, () => patch(id, { mb: Math.round(from * (1 - eased)) }));
      }
    },
    [patch],
  );

  const pointAt = useCallback(
    (id: string, glide = true) => {
      const el = rows.current[id];
      if (!el || !frame.current) return;
      const r = rel(el);
      setPointer((p) => ({ ...p, x: r.x + Math.min(132, r.w * 0.55), y: r.y + r.h / 2, jump: !glide }));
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
      at(9000, () => sleep(notes.id, notes.mb));
      if (!narrow) {
        at(12000, () => setState((s) => ({ ...s, keysLit: true, picker: { open: true, q: "auth", hi: 1, user: false } })));
        at(15000, () => setState((s) => ({ ...s, keysLit: false, picker: CLOSED })));
      }
      at(narrow ? 12000 : 18000, () => restartRef.current());
      return;
    }

    // 1. The working tab streams its lines.
    stream(login.id, 0, login.lines.length, [260, 300, 200, 320, 260, 220, 300, 240], 200);
    // 2. Another tab finishes and waits on you; the porchlight moves under it.
    at(2400, () => patch(hero.id, { status: "waiting", shown: asks }));
    // 3. A pointer goes over and opens it.
    at(2900, showPointer);
    at(3000, () => pointAt(hero.id));
    at(3640, () => {
      click();
      select(hero.id);
    });
    // 4. You answer, and it gets back to work.
    at(4080, () => patch(hero.id, { draft: "1" }));
    at(4440, () => {
      patch(hero.id, { draft: "", status: "working", shown: asks + 1 });
      const end = stream(hero.id, asks + 1, hero.lines.length, [520, 300, 220, 260]);
      later(uTimers, end + 320, () => patch(hero.id, { status: "running" }));
    });
    // 5. Then the pointer wakes a sleeping tab into the same session.
    at(5000, () => pointAt(dark.id));
    at(5640, () => {
      click();
      select(dark.id);
      wake(dark);
    });
    at(6300, hidePointer);
    // 6. An idle tab falls asleep and gives its memory back.
    at(7000, () => sleep(notes.id, notes.mb));
    // 7. alt+g: the picker slides over the pane and finds "auth".
    // (A phone's window has no footer to light and no room for the picker,
    // so its loop ends sooner, on the woken tab.)
    if (!narrow) {
      at(8100, () => setState((s) => ({ ...s, keysLit: true })));
      at(8220, () => setPicker({ open: true, q: "", hi: 0, user: false }));
      "auth".split("").forEach((_, i) => at(8500 + i * 90, () => setPicker({ q: "auth".slice(0, i + 1), hi: 0 })));
      at(9050, () => setPicker({ hi: 1 }));
      at(9900, () => setState((s) => ({ ...s, keysLit: false, picker: { ...s.picker, open: false } })));
    }
    at(narrow ? 10000 : 11000, () => restartRef.current());
  }, [click, hidePointer, patch, pointAt, select, setPicker, showPointer, sleep, stream, wake]);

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
      if (hover || focus || flags.current.userPicker) {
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
    setState((s) => (s.picker.open && !s.picker.user ? { ...s, picker: CLOSED, keysLit: false } : { ...s, keysLit: false }));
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
    setState((s) => ({ ...s, keysLit: true, picker: { open: true, q: "", hi: 0, user: true } }));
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
  // when this window is on screen and has a pane to show it in.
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

  // ---------- porchlight under the tab that waits ----------

  const waiting = defs.find((d) => state.tabs[d.id]?.status === "waiting")?.id ?? null;
  useLayoutEffect(() => {
    const el = waiting ? rows.current[waiting] : null;
    if (!el || !frame.current) return;
    const r = rel(el);
    setGlow({ x: r.x + 24, y: r.y + r.h / 2 });
  }, [waiting, fit, rel]);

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
  const awake = defs.filter((d) => state.tabs[d.id]?.status !== "asleep").length;
  const narrow = fit.mode === "narrow";
  const groups: { folder: string; tabs: TabDef[] }[] = [
    { folder: "api", tabs: defs.filter((d) => d.folder === "api") },
    { folder: "site", tabs: defs.filter((d) => d.folder === "site") },
    { folder: "", tabs: defs.filter((d) => d.folder === "") },
  ];
  let n = 0;

  const rowsEl = groups.map((g) => (
    <div key={g.folder || "loose"} className={g.folder ? "" : "mt-1"}>
      {g.folder && (
        <div className={css.enter} style={{ "--n": n++ } as React.CSSProperties}>
          <FolderHead name={g.folder} count={g.tabs.length} />
        </div>
      )}
      <div className="space-y-px">
        {g.tabs.map((def) => (
          <Row
            key={def.id}
            ref={(el) => {
              rows.current[def.id] = el;
            }}
            def={def}
            st={state.tabs[def.id]}
            selected={def.id === state.active}
            indent={!!g.folder}
            n={n++}
            added={def.id === state.extra?.id}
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
        ))}
      </div>
    </div>
  ));

  const sidebar = (
    <aside
      className={`flex flex-col bg-app-side ${narrow ? "w-full" : "flex-none border-r border-app-line"}`}
      style={narrow ? undefined : { width: SIDEBAR }}
      aria-label="tabs"
    >
      <div className={`${css.enter} flex h-11 flex-none items-center gap-2.5 pr-3 pl-4`} style={{ "--n": 0 } as React.CSSProperties}>
        <span className="font-sans text-[13px] font-semibold tracking-[-0.01em] text-app-fg">kennel</span>
        <span className="ml-auto font-term text-[11px] tabular-nums text-app-muted">
          {awake}/{defs.length}
        </span>
        {!narrow && (
          <>
            <FolderPlus className="size-3.5 text-app-muted" strokeWidth={1.5} aria-hidden />
            <Plus className="size-3.5 text-app-muted" strokeWidth={1.5} aria-hidden />
            <PanelLeft className="size-3.5 text-app-muted" strokeWidth={1.5} aria-hidden />
          </>
        )}
      </div>
      <nav className="flex-1 overflow-hidden px-2 pb-2">{rowsEl}</nav>
      {/* The footer's rows are keys; a phone has none, and the room goes to
          the pane instead. */}
      {!narrow && (
        <div className="flex-none space-y-px border-t border-app-line p-2">
          <Foot icon={<Plus className="size-3.5" strokeWidth={1.5} />} label="new tab" keys="alt+n" />
          <Foot
            icon={<Search className="size-3.5" strokeWidth={1.5} />}
            label="open a session"
            keys="alt+g"
            lit={state.keysLit}
            onClick={() => openPicker()}
          />
          <Foot icon={<Settings className="size-3.5" strokeWidth={1.5} />} label="settings" keys="ctrl+," />
        </div>
      )}
    </aside>
  );

  // On a phone the pane sits under the sidebar at a fixed height, so the
  // window never changes size as tabs wake, work and sleep, and the resume
  // line a woken tab prints (the whole point) is right under your thumb.
  const paneEl = (
    <section
      ref={pane}
      className={`relative flex min-w-0 flex-col ${narrow ? "h-[232px] flex-none border-t border-app-line" : "flex-1"}`}
      aria-label={`${active.name}, the open tab`}
    >
      <header
        className={`flex flex-none items-center gap-3 border-b border-app-line pr-3 pl-4 text-[12.5px] ${narrow ? "h-10" : "h-11"}`}
      >
        {/* Keyed by tab, so the title cross-fades with the pane below it. */}
        <span key={active.id} className={`${reduce ? css.fadeIn : css.swap} flex min-w-0 items-center gap-2.5`}>
          <span className="truncate font-sans text-[13px] font-semibold tracking-[-0.01em] text-app-fg">{active.name}</span>
          <span className={`truncate font-term text-[11.5px] text-app-muted ${narrow ? "max-[379px]:hidden" : ""}`}>
            {active.path}
          </span>
          <span className="flex flex-none items-center gap-1.5 font-sans text-app-muted">
            <Mark status={ast.status} />
            {statusLabel[ast.status]}
          </span>
          {ast.status !== "asleep" && (
            <span className="flex-none font-term text-[11.5px] tabular-nums text-app-muted">· {ast.mb} MB</span>
          )}
        </span>
        {!narrow && (
          <span aria-hidden className="ml-auto flex flex-none items-center gap-3 text-app-muted">
            <Columns2 className="size-3.5" strokeWidth={1.5} />
            <Ellipsis className="size-3.5" strokeWidth={1.5} />
          </span>
        )}
      </header>
      {ast.status === "asleep" ? (
        <AsleepPane key={`zz-${active.id}`} def={active} />
      ) : (
        <Terminal
          key={active.id}
          def={active}
          st={ast}
          live={on}
          fresh={ast.resumed && ast.shown === 0}
          reduce={reduce}
          compact={narrow}
        />
      )}
      {!narrow && (
        <>
          <div aria-hidden data-open={state.picker.open} className={`${css.scrim} absolute inset-0 z-[9]`} />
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
        </>
      )}
    </section>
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
        <div
          style={scaled ? { width: W, transform: `scale(${fit.k})`, transformOrigin: "0 0" } : undefined}
        >
          <div ref={frame} className={`relative isolate ${seen ? css.entered : ""}`}>
            <div
              aria-hidden
              data-on={!!(waiting && glow)}
              className={`${css.glow} -z-[1]`}
              style={{
                transform: glow ? `translate3d(${glow.x}px, ${glow.y}px, 0)` : "translate3d(0, 200px, 0)",
                opacity: waiting && glow ? 1 : 0,
              }}
            />
            <AppWindow>
              <div
                data-dip={dip}
                className={`${css.content} flex ${narrow ? "flex-col" : "h-[560px]"}`}
              >
                {sidebar}
                {paneEl}
              </div>
            </AppWindow>
            {!reduce && <FakePointer {...pointer} />}
          </div>
        </div>
      </motion.div>
    </div>
  );
}
