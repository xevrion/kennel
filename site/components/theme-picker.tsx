"use client";

import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { THEMES, type Theme } from "@/lib/themes";
import { applyTheme } from "@/lib/apply-theme";

function Swatch({ theme, size = 18 }: { theme: Theme; size?: number }) {
  return (
    <span
      className="relative inline-flex flex-none overflow-hidden rounded-full"
      style={{ width: size, height: size, background: theme.bg, boxShadow: `inset 0 0 0 1px ${theme.fg}26` }}
      aria-hidden
    >
      <span className="absolute right-0 bottom-0 h-1/2 w-1/2" style={{ background: theme.accent }} />
      <span className="absolute bottom-0 left-0 h-1/2 w-1/2" style={{ background: theme.warn }} />
    </span>
  );
}

// The theme lives on <html data-theme>, set before the first paint by the
// layout's script and afterwards by applyTheme.
const readTheme = () => document.documentElement.dataset.theme ?? "kennel";
function watchTheme(changed: () => void) {
  const observer = new MutationObserver(changed);
  observer.observe(document.documentElement, { attributeFilter: ["data-theme"] });
  return () => observer.disconnect();
}

export function ThemePicker() {
  const [open, setOpen] = useState(false);
  const current = useSyncExternalStore(watchTheme, readTheme, () => "kennel");
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onDown = (e: PointerEvent) => {
      if (!box.current?.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setOpen(false);
    document.addEventListener("pointerdown", onDown);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("pointerdown", onDown);
      document.removeEventListener("keydown", onKey);
    };
  }, [open]);

  const pick = (theme: Theme) => applyTheme(theme, true);
  const theme = THEMES.find((t) => t.id === current) ?? THEMES[0];
  const dark = THEMES.filter((t) => t.dark && t.id !== "kennel");
  const light = THEMES.filter((t) => !t.dark);

  return (
    <div ref={box} className="relative">
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        aria-expanded={open}
        aria-haspopup="dialog"
        className="press flex h-8 items-center gap-2 rounded-lg px-2.5 text-[13px] text-muted hover:bg-raised hover:text-fg"
      >
        <Swatch theme={theme} size={16} />
        <span className="hidden md:inline">{theme.name}</span>
      </button>
      <div
        role="dialog"
        aria-label="themes"
        className="absolute top-[calc(100%+8px)] right-0 w-[min(560px,calc(100vw-24px))] origin-top-right rounded-2xl bg-base p-3 transition-[opacity,transform] duration-200 ease-(--ease-out) surface"
        style={{
          opacity: open ? 1 : 0,
          transform: open ? "none" : "scale(0.96) translateY(-4px)",
          pointerEvents: open ? "auto" : "none",
          visibility: open ? "visible" : "hidden",
        }}
      >
        <p className="px-2 pt-1 pb-2 text-[12px] text-subtle">
          Try the page in any theme the app ships.
        </p>
        <button
          type="button"
          onClick={() => pick(THEMES[0])}
          aria-pressed={current === "kennel"}
          className={`mb-1.5 flex h-8 w-full items-center gap-2 rounded-lg px-2 text-left text-[12.5px] transition-colors duration-150 ${
            current === "kennel" ? "bg-raised text-fg" : "text-muted hover:bg-raised hover:text-fg"
          }`}
        >
          <Swatch theme={THEMES[0]} size={14} />
          kennel, the site&rsquo;s own
        </button>
        {[dark, light].map((group, i) => (
          <div key={i} className="grid grid-cols-2 gap-0.5 sm:grid-cols-3">
            {group.map((t) => (
              <button
                key={t.id}
                type="button"
                onClick={() => pick(t)}
                aria-pressed={t.id === current}
                className={`flex h-8 items-center gap-2 rounded-lg px-2 text-left text-[12.5px] transition-colors duration-150 ${
                  t.id === current ? "bg-raised text-fg" : "text-muted hover:bg-raised hover:text-fg"
                }`}
              >
                <Swatch theme={t} size={14} />
                <span className="truncate">{t.name}</span>
              </button>
            ))}
            {i === 0 && <div className="col-span-full my-1.5 h-px bg-line" />}
          </div>
        ))}
      </div>
    </div>
  );
}
