import { Library } from "@/components/sessions/library";
import { Band, BandHead, BandNote } from "@/components/ui/band";
import { Section, Wrap } from "@/components/ui/frame";
import { SECTIONS } from "@/lib/sections";

// 03 Sessions (DESIGN.md): every session on disk, one key away. One band
// between the section's rules: the heading and three notes, beside the
// drawing of a session found and lifted into kennel's window
// (components/sessions/library.tsx).

const NOTES = [
  { title: "One key", keys: "alt+g", text: "Every claude and codex session on this computer, from any project." },
  { title: "Search what was said", keys: "tab", text: "Not just titles: inside every transcript." },
  { title: "Right where it left off", keys: "enter", text: "It opens in a tab and resumes. A session never gets two." },
];

export function Sessions() {
  return (
    <Section {...SECTIONS.sessions}>
      <Wrap>
        <Band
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
      </Wrap>
    </Section>
  );
}
