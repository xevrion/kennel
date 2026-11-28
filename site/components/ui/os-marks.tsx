import type { Os } from "@/lib/release";

// The three systems' marks, drawn small and plain for the download buttons:
// an apple, four panes, a penguin. currentColor, sized by the caller.

const PATHS: Record<Os, string> = {
  macos:
    "M11.2 8.6c0-1.5 1.2-2.2 1.3-2.3-.7-1-1.8-1.2-2.2-1.2-.9-.1-1.8.6-2.3.6-.5 0-1.2-.5-2-.5-1.1 0-2.1.6-2.7 1.6-1.2 2.1-.3 5.1.9 6.8.6.8 1.2 1.7 2.1 1.7.8 0 1.2-.5 2.2-.5s1.3.5 2.2.5c.9 0 1.5-.8 2-1.7.6-.9.9-1.8.9-1.9 0 0-1.6-.6-1.6-2.4Zm-1.4-5c.4-.5.7-1.2.6-1.9-.6 0-1.4.4-1.8.9-.4.4-.7 1.1-.6 1.8.7.1 1.4-.3 1.8-.8Z",
  windows: "M2 2h5.5v5.5H2Zm6.5 0H14v5.5H8.5ZM2 8.5h5.5V14H2Zm6.5 0H14V14H8.5Z",
  linux:
    "M8 1.2c-1.7 0-2.6 1.4-2.6 3.1 0 1-.3 1.6-.9 2.5C3.6 8 2.8 9.4 2.8 11c0 .5.1.9.3 1.3-.6.3-1.1.7-1.1 1.2 0 .7 1.2.9 2.4 1.1.9.2 1.4.6 2 .6.5 0 .8-.3 1.6-.3s1.1.3 1.6.3c.6 0 1.1-.4 2-.6 1.2-.2 2.4-.4 2.4-1.1 0-.5-.5-.9-1.1-1.2.2-.4.3-.8.3-1.3 0-1.6-.8-3-1.7-4.2-.6-.9-.9-1.5-.9-2.5 0-1.7-.9-3.1-2.6-3.1Zm0 5.6c1.4 0 2.5 1.7 2.5 3.8 0 1.4-1.1 2.3-2.5 2.3s-2.5-.9-2.5-2.3c0-2.1 1.1-3.8 2.5-3.8ZM7 3.4c.3 0 .5.3.5.7s-.2.7-.5.7-.5-.3-.5-.7.2-.7.5-.7Zm2 0c.3 0 .5.3.5.7s-.2.7-.5.7-.5-.3-.5-.7.2-.7.5-.7Z",
};

export function OsMark({ os, className = "size-4" }: { os: Os; className?: string }) {
  return (
    <svg viewBox="0 0 16 16" fill="currentColor" fillRule="evenodd" className={`flex-none ${className}`} aria-hidden>
      <path d={PATHS[os]} />
    </svg>
  );
}
