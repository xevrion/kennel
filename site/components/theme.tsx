"use client";

import { Moon, Sun } from "lucide-react";
import { ThemeProvider as Themes, useTheme } from "next-themes";
import { useHotkey } from "@/lib/use-hotkey";

// Light or dark, as a class on <html>. The page opens dark; the choice is
// remembered per browser.
export function ThemeProvider({ children }: { children: React.ReactNode }) {
  return (
    <Themes attribute="class" defaultTheme="dark" enableSystem={false} disableTransitionOnChange>
      {children}
    </Themes>
  );
}

// The nav's sun and moon. `d` flips it from anywhere on the page. Both
// icons are drawn and CSS picks one, so the server's markup matches
// whichever theme the browser opens in.
export function ThemeToggle({ className = "" }: { className?: string }) {
  const { resolvedTheme, setTheme } = useTheme();
  const flip = () => setTheme(resolvedTheme === "light" ? "dark" : "light");
  useHotkey("d", flip);
  return (
    <button
      type="button"
      onClick={flip}
      aria-label="switch light and dark"
      aria-keyshortcuts="d"
      title="Light or dark (d)"
      className={`press inline-flex size-9 items-center pointer-coarse:size-11 justify-center rounded-full text-ash transition-colors duration-(--dur-hover) hover:bg-pane hover:text-chalk ${className}`}
    >
      <Sun aria-hidden className="hidden size-[17px] dark:block" strokeWidth={1.75} />
      <Moon aria-hidden className="size-[17px] dark:hidden" strokeWidth={1.75} />
    </button>
  );
}
