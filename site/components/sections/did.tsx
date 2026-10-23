import { AskScene, BrakeScene, UndoScene } from "@/components/did/scenes";
import { Dashes, Section, Wrap } from "@/components/ui/frame";
import { Keys } from "@/components/ui/keys";
import { SectionHead } from "@/components/ui/section-head";
import { SECTIONS } from "@/lib/sections";

// 01 Take it back: the three things kennel is built around, side by side in
// one band that runs out to the rails, split by dashed lines. Each cell plays
// its feature as a short loop, then a title and one line. The limits of each
// live in the FAQ.

const THREE = [
  {
    keys: "alt+shift+u",
    title: "Undo what an agent did",
    scene: <UndoScene />,
    text: "An rm -rf or a git reset --hard? Preview what changed and bring the files back.",
  },
  {
    keys: "alt+shift+y",
    title: "Ask who wrote a line",
    scene: <AskScene />,
    text: "Point at a line and open the session that wrote it, with the question typed in.",
  },
  {
    keys: null,
    title: "Brake the tab eating your limit",
    scene: <BrakeScene />,
    text: "See each tab's share of your usage, and stop it when it hits the cap you set.",
  },
] as const;

export function Did() {
  return (
    <Section {...SECTIONS.did} className="pb-[clamp(3rem,6vw,5rem)]">
      <Wrap className="pt-[clamp(2.5rem,5vw,4.5rem)]">
        <SectionHead
          title={["Undo, ask,", "brake."]}
        />
        {/* The band reaches the rails: the Wrap's padding, taken back. */}
        <div className="relative -mx-5 mt-14 sm:-mx-8">
          <Dashes />
          <ul className="grid grid-cols-1 lg:grid-cols-3">
            {THREE.map((f, i) => (
              <li key={f.title} className="relative flex flex-col px-6 pt-4 pb-8 sm:px-10">
                {i > 0 && <Dashes className="absolute inset-x-0 top-0 lg:hidden" />}
                {i > 0 && <Dashes vertical className="absolute inset-y-0 left-0 max-lg:hidden" />}
                {f.scene}
                <div className="mt-4 flex items-center justify-between gap-3">
                  <h3 className="t-title text-[17px] text-chalk">{f.title}</h3>
                  {f.keys ? <Keys keys={f.keys} /> : <span className="t-small text-smoke">tab menu</span>}
                </div>
                <p className="t-small mt-2">{f.text}</p>
              </li>
            ))}
          </ul>
          <Dashes />
        </div>
      </Wrap>
    </Section>
  );
}
