import type { Theme } from "./themes";

export const THEME_KEY = "kennel-site-theme";

// Dark themes sit on a page a shade below their sidebar; light ones on it.
function page(theme: Theme) {
  if (!theme.dark) return theme.bgAlt;
  return `color-mix(in oklab, ${theme.bgAlt} 72%, black)`;
}

export function themeVars(theme: Theme): Record<string, string> {
  return {
    "--k-page": page(theme),
    "--k-bg": theme.bg,
    "--k-bg-alt": theme.bgAlt,
    "--k-fg": theme.fg,
    "--k-muted": theme.muted,
    "--k-accent": theme.accent,
    "--k-working": theme.working ?? theme.accent,
    "--k-ok": theme.ok,
    "--k-warn": theme.warn,
    "--k-danger": theme.danger,
    "--k-blue": theme.blue,
  };
}

export function applyTheme(theme: Theme, animate: boolean) {
  const root = document.documentElement;
  if (animate) root.classList.add("theming");
  for (const [name, value] of Object.entries(themeVars(theme))) root.style.setProperty(name, value);
  root.style.colorScheme = theme.dark ? "dark" : "light";
  root.dataset.theme = theme.id;
  document.querySelector('meta[name="theme-color"]')?.setAttribute("content", theme.bgAlt);
  if (animate) window.setTimeout(() => root.classList.remove("theming"), 420);
  try {
    localStorage.setItem(THEME_KEY, theme.id);
  } catch {}
}
