import { Library } from "@/components/sessions/library";
import { Band, BandHead, BandNote } from "@/components/ui/band";
import { Section } from "@/components/ui/frame";
import { SECTIONS } from "@/lib/sections";

// 02 Sessions (DESIGN.md): every session on disk, one key away. One band
// between the section's rules: the heading and four notes, beside the
// drawing of a session found and lifted into kennel's window
// (components/sessions/library.tsx).

const NOTES = [
  { title: "One key", keys: "alt+g", text: "Every Claude and Codex session on this computer, from any project." },
  {
    title: "Search what was said",
    keys: "tab",
    text: "Not just titles: inside every transcript, and in what your tabs printed, up to 30 lines of it. A finished tab isn't searched.",
  },
  { title: "Right where it left off", keys: "enter", text: "It opens in a tab and resumes. If another program may have it open, Kennel asks first, and can open it once that program quits." },
  { title: "Fork it, or copy its id", keys: "alt+shift+b", text: "Fork a Claude session into a new tab, or copy its id or its transcript's path." },
];

export function Sessions() {
  return (
    <Section {...SECTIONS.sessions}>
      <Band
        glow="sessions"
        side={
          <>
            <BandHead title={["Every session", "you ever ran."]} lede="One key finds any of them, and opens it right where it left off." />
            {NOTES.map((n) => (
              <BandNote key={n.title} {...n} />
            ))}
          </>
        }
        art={<Library className="h-auto w-full max-w-[560px]" />}
      />
    </Section>
  );
}
