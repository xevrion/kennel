"use client";

import { useEffect, useRef, useState } from "react";
import { StatusMark, type Status } from "./marks";

type Note = { id: number; tab: string; status: Status; what: string; where: string };

const NOTES: Omit<Note, "id">[] = [
  { tab: "hero copy", status: "waiting", what: "is waiting on you", where: "“Which one should I use?”" },
  { tab: "fix login 500", status: "running", what: "finished", where: "14 tests pass · ~/Coding/api" },
  { tab: "rate limiter", status: "waiting", what: "is waiting on you", where: "“Allow edits to src/routes.rs?”" },
  { tab: "upgrade to next 16", status: "running", what: "finished", where: "build green · ~/Coding/site" },
  { tab: "ws leak", status: "waiting", what: "is waiting on you", where: "“Run the load test now?”" },
];

const SHOWN = 3;

export function ToastStack() {
  const [notes, setNotes] = useState<Note[]>(() =>
    NOTES.slice(0, SHOWN)
      .map((n, i) => ({ ...n, id: i }))
      .reverse(),
  );
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const next = useRef(SHOWN);

  useEffect(() => {
    let timer: number | undefined;
    let visible = false;
    const tick = () => {
      if (!visible || document.hidden) return;
      const n = next.current++;
      setNotes((ns) => [{ ...NOTES[n % NOTES.length], id: n }, ...ns].slice(0, SHOWN + 1));
    };
    const io = new IntersectionObserver(([e]) => {
      visible = e.isIntersecting;
      window.clearInterval(timer);
      if (visible) timer = window.setInterval(tick, 3200);
    });
    if (box.current) io.observe(box.current);
    return () => {
      io.disconnect();
      window.clearInterval(timer);
    };
  }, []);

  return (
    <div
      ref={box}
      className="relative mx-auto h-[280px] w-full max-w-[400px] pt-16"
      onPointerEnter={() => setOpen(true)}
      onPointerLeave={() => setOpen(false)}
    >
      {notes.map((n, i) => {
        const gone = i >= SHOWN;
        // Stacked, each card behind is a little smaller and peeks out below;
        // spread apart while the pointer is over them.
        const y = open ? i * 82 : i * 14;
        const scale = open ? 1 : 1 - i * 0.05;
        return (
          <div
            key={n.id}
            className="toast absolute inset-x-0 top-16 flex items-start gap-3 rounded-2xl bg-base p-4 surface"
            style={
              {
                "--y": `${y}px`,
                "--s": scale,
                "--o": gone ? 0 : i === 0 || open ? 1 : 0.9 - i * 0.15,
                zIndex: 10 - i,
              } as React.CSSProperties
            }
          >
            <span className="mt-1">
              <StatusMark status={n.status} />
            </span>
            <div className="min-w-0 flex-1">
              <p className="truncate text-[14px] text-fg">
                <span className="font-medium">{n.tab}</span> {n.what}
              </p>
              <p className="mt-0.5 truncate text-[12.5px] text-subtle">{n.where}</p>
            </div>
            <span className="flex-none text-[11.5px] text-subtle">now</span>
          </div>
        );
      })}
    </div>
  );
}
