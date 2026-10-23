import { Library } from "@/components/sessions/library";
import { Dashes, Section, Wrap } from "@/components/ui/frame";
import { Keys } from "@/components/ui/keys";
import { SectionHead } from "@/components/ui/section-head";
import { SECTIONS } from "@/lib/sections";

// 03 Sessions (DESIGN.md): every session on disk, one key away. A band out
// to the rails: three short notes, and beside them the drawing of a session
// found and lifted into kennel's window (components/sessions/library.tsx).
// The mirror of the agents band above it, so the two don't read as one.

const NOTES = [
  { title: "One key", keys: "alt+g", text: "Every claude and codex session on this computer, from any project." },
  { title: "Search what was said", keys: "tab", text: "Not just titles: inside every transcript." },
  { title: "Right where it left off", keys: "enter", text: "It opens in a tab and resumes. A session never gets two." },
];

export function Sessions() {
  return (
    <Section {...SECTIONS.sessions} className="pb-[clamp(3rem,6vw,5rem)]">
      <Wrap className="pt-[clamp(2.5rem,5vw,4.5rem)]">
        <SectionHead
          title={["Every session", "you ever ran."]}
          lede="One key finds any of them, and opens it right where it left off."
        />
        {/* The band reaches the rails: the Wrap's padding, taken back. */}
        <div className="relative -mx-5 mt-14 sm:-mx-8">
          <Dashes />
          <div className="grid lg:grid-cols-[340px_1fr]">
            <ul className="relative flex flex-col max-lg:order-2">
              <Dashes vertical className="absolute inset-y-0 right-0 max-lg:hidden" />
              {NOTES.map((n, i) => (
                <li key={n.title} className="relative flex flex-1 flex-col justify-center px-6 py-7 sm:px-10">
                  <Dashes className={`absolute inset-x-0 top-0 ${i === 0 ? "lg:hidden" : ""}`} />
                  <div className="flex items-center justify-between gap-3">
                    <h3 className="t-title text-[16px] text-chalk">{n.title}</h3>
                    <Keys keys={n.keys} />
                  </div>
                  <p className="t-small mt-1.5">{n.text}</p>
                </li>
              ))}
            </ul>
            <div className="flex items-center justify-center px-3 py-10 sm:px-10">
              <Library className="h-auto w-full max-w-[580px]" />
            </div>
          </div>
          <Dashes />
        </div>
      </Wrap>
    </Section>
  );
}
