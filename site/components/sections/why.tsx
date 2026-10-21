"use client";

import { Section, Wrap } from "@/components/ui/frame";
import { StatusMark } from "@/components/ui/marks";
import { SectionHead } from "@/components/ui/section-head";
import { SECTIONS } from "@/lib/sections";
import { useSeen } from "@/lib/use-visible";

// 07 Why kennel: a ledger, not cards. One panel, two columns read across:
// "kennel does" (each row a light that comes on) and "kennel doesn't" (each
// row asleep). The rows line up across the columns on a subgrid. When the
// ledger first scrolls into view the "does" lights wake one by one, the
// way the app wakes a tab; the "doesn't" rings stay asleep.

const DOES = [
  ["Start from the sessions you have", "Any Claude or Codex session on your disk opens in a tab. Nothing to import, nothing to start over."],
  ["Run the real CLI, untouched", "A tab runs claude or codex exactly as it ships, so new features work the day they land."],
  ["Resume each tab by its exact session id", "Close it, reboot or crash. Every tab comes back to its own session, not just the folder."],
  ["Put idle tabs to sleep and give the memory back", "A tab you aren't using stops its process, and wakes into the same session when you need it."],
  // The memory figure lives in 09 Numbers, measured; not said twice.
  ["Run native", "Rust, drawn on the GPU, no browser inside."],
] as const;

const DOESNT = [
  ["Install hooks or plugins in your agents", "Working and waiting come from what Claude and Codex already report."],
  [
    <>
      Edit <span className="t-code">~/.claude</span> or <span className="t-code">~/.codex</span>, or read your login
    </>,
    "Your settings files stay yours. Usage limits come from what the CLIs show, never your credentials.",
  ],
  ["Need an account", "No sign-up, no telemetry, no server to talk to."],
  ["Open network connections of its own", "Your agents talk to their servers as they would in any terminal, codex too when kennel asks it for your limits."],
  ["Add a chat window, task board or agent of its own", "kennel keeps your sessions in order. What the agents do is up to you."],
] as const;

// The lit mark, waking with a delay so the column lights row by row.
function Lit({ on, i }: { on: boolean; i: number }) {
  return (
    <span
      aria-hidden
      className={`relative flex size-2 flex-none items-center justify-center rounded-full border-[1.5px] transition-colors duration-(--dur-wake) ${on ? "border-lamp" : "border-soot"}`}
      style={{ transitionDelay: on ? `${200 + i * 90}ms` : "0ms" }}
    >
      <span
        className="size-full rounded-full bg-lamp transition-[transform,opacity] duration-(--dur-wake) ease-(--ease-wake)"
        style={{
          transform: on ? "scale(1)" : "scale(0.2)",
          opacity: on ? 1 : 0,
          transitionDelay: on ? `${200 + i * 90}ms` : "0ms",
        }}
      />
    </span>
  );
}

function Column({
  head,
  rows,
  lit,
  className = "",
}: {
  head: string;
  rows: readonly (readonly [React.ReactNode, string])[];
  lit?: boolean;
  className?: string;
}) {
  return (
    <div className={`md:row-span-6 md:grid md:grid-rows-subgrid ${className}`}>
      {/* The head sits on the rows' own grid: its mark over theirs, its
          words over their titles. */}
      <h3 className="t-label grid h-12 grid-cols-[10px_1fr] items-center gap-x-4 px-5 text-ash sm:px-7">
        <span className="flex justify-center">
          {lit !== undefined ? <Lit on={lit} i={-2} /> : <StatusMark status="asleep" label={false} />}
        </span>
        {head}
      </h3>
      <ul className="contents">
        {rows.map(([title, text], i) => (
          <li key={i} className="grid grid-cols-[10px_1fr] gap-x-4 border-t border-rule px-5 py-5 sm:px-7 sm:py-6">
            <span className="flex h-[21px] items-center justify-center">
              {lit !== undefined ? <Lit on={lit} i={i} /> : <StatusMark status="asleep" label={false} />}
            </span>
            <div>
              <p className="t-title text-[16px] text-chalk">{title}</p>
              <p className="t-small mt-1.5 max-w-[46ch]">{text}</p>
            </div>
          </li>
        ))}
      </ul>
    </div>
  );
}

export function Why() {
  const [ref, seen] = useSeen<HTMLDivElement>("0px 0px -20% 0px");
  return (
    <Section {...SECTIONS.why} className="pb-[clamp(5rem,9vw,8.5rem)]">
      <Wrap className="pt-[clamp(2.5rem,5vw,4.5rem)]">
        <SectionHead title={["Built around the sessions", "you already have."]} />
        <div ref={ref} className="panel mt-14 grid overflow-hidden md:grid-cols-2 md:grid-rows-[auto_repeat(5,auto)]">
          <Column head="kennel does" rows={DOES} lit={seen} />
          <Column head="kennel doesn't" rows={DOESNT} className="border-t border-rule md:border-t-0 md:border-l" />
        </div>
      </Wrap>
    </Section>
  );
}
