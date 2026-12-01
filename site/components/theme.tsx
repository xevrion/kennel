"use client";

import { Moon, Sun } from "lucide-react";
import { ThemeProvider as Themes, useTheme } from "next-themes";
import { useEffect } from "react";
import { afterPaint, whenIdle } from "@/lib/gpu";
import { useHotkey } from "@/lib/use-hotkey";
import { cn } from "@/lib/utils";

// Light or dark, as a class on <html>. The page opens dark; the choice is
// remembered per browser.
export function ThemeProvider({ children }: { children: React.ReactNode }) {
  // A flip restyles every element on the page, which on a slow machine is
  // what makes it lag. Once the page has drawn and laid out every section
  // at its real size, `settled` lets the sections off screen skip their
  // styles until they come back (content-visibility in globals.css), so a
  // flip restyles only what you can see. Waiting for that first layout
  // keeps the page's height, and where the nav's links land, exact.
  useEffect(() => {
    let idle: (() => void) | undefined;
    const paint = afterPaint(() => {
      idle = whenIdle(() => document.documentElement.classList.add("settled"), 2000);
    });
    return () => {
      paint();
      idle?.();
    };
  }, []);

  return (
    <Themes attribute="class" defaultTheme="dark" enableSystem={false}>
      {children}
    </Themes>
  );
}

// The nav's sun and moon. `d` flips it from anywhere on the page. Both
// icons are drawn and CSS picks one, so the server's markup matches
// whichever theme the browser opens in.
export function ThemeToggle({ className = "" }: { className?: string }) {
  const { resolvedTheme, setTheme } = useTheme();
  const flip = () => flipTheme(resolvedTheme === "light" ? "dark" : "light", setTheme);
  useHotkey("d", flip);
  return (
    <button
      type="button"
      onClick={flip}
      aria-label="Switch light and dark"
      aria-keyshortcuts="d"
      title="Light or dark (D)"
      className={cn(
        "press inline-flex size-9 items-center justify-center rounded-full text-ash transition-colors duration-(--dur-hover) hover:bg-pane hover:text-chalk pointer-coarse:size-11",
        className,
      )}
    >
      <Sun aria-hidden className="hidden size-[17px] dark:block" strokeWidth={1.75} />
      <Moon aria-hidden className="size-[17px] dark:hidden" strokeWidth={1.75} />
    </button>
  );
}

// The flip sets the class itself, in the key's or the click's own task, so
// the very next frame paints the new theme; next-themes only remembers the
// choice. Every colour has to change at once, not each control on its own
// hover transition, so transitions are off for that frame and come back
// once it has painted. (A cross-fade through the View Transitions API was
// tried: it holds the new theme back by a frame and restyles the page an
// extra time to start.)
function flipTheme(next: "light" | "dark", remember: (theme: string) => void) {
  const root = document.documentElement;
  const still = document.createElement("style");
  still.textContent = "*,*::before,*::after{transition:none!important}";
  document.head.append(still);
  root.classList.remove("light", "dark");
  root.classList.add(next);
  root.style.colorScheme = next;
  remember(next);
  afterPaint(() => still.remove());
}
