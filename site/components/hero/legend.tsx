import { Live } from "@/components/ui/live";
import { StatusMark, type Status } from "@/components/ui/marks";

// The four marks, taught once at the top: the rest of the page (and the
// app) speaks in them. On the page a running process is a lamplight dot;
// pilot green stays inside drawings of the app (BRAND.md, "The status marks").
const MARKS: { status: Status; label: string }[] = [
  { status: "working", label: "working" },
  { status: "waiting", label: "waiting on you" },
  { status: "running", label: "running" },
  { status: "asleep", label: "asleep" },
];

export function Legend({ className = "" }: { className?: string }) {
  return (
    <Live as="div" className={className}>
      <ul aria-label="what the marks mean" className="space-y-[9px]">
        {MARKS.map((m, i) => (
          // A plain line (not a flex row), so the legend's last baseline is
          // its last label's, and it can sit on the headline's baseline.
          <li key={m.status} className="t-label whitespace-nowrap text-ash" style={{ "--i": i } as React.CSSProperties}>
            <span className="mr-3 inline-flex size-3 items-center justify-center align-middle">
              <StatusMark status={m.status} size="md" label={false} tone="page" />
            </span>
            <span>{m.label}</span>
          </li>
        ))}
      </ul>
    </Live>
  );
}
