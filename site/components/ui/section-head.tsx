import { RiseLines } from "./rise";

// A section's heading: Funnel Display lines that rise in once, and a lede
// that opens with its point in chalk (a <b>) and goes on in ash.
//
//   <SectionHead
//     title={["Pull the plug.", "Lose nothing."]}
//     lede={<><b>kennel saves each tab's session id the moment it changes.</b> Even a kill -9 loses nothing.</>}
//   />

export function SectionHead({
  title,
  lede,
  className = "",
  ledeClassName = "",
}: {
  title: React.ReactNode[];
  lede?: React.ReactNode;
  className?: string;
  ledeClassName?: string;
}) {
  return (
    <div className={className}>
      <RiseLines as="h2" lines={title} className="t-h2 text-chalk" />
      {lede && <div className={`t-lede mt-6 max-w-[44ch] space-y-4 ${ledeClassName}`}>{lede}</div>}
    </div>
  );
}
