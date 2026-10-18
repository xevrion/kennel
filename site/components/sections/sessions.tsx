import { SessionWall } from "@/components/session-wall";
import { Section, Wrap } from "@/components/ui/frame";
import { SectionHead } from "@/components/ui/section-head";
import { SECTIONS } from "@/lib/sections";

// 02 Sessions (DESIGN.md): every session on disk, one key away. The wall
// runs the full width of the page; you can search it.
export function Sessions() {
  return (
    // The wall's own padding and faded bottom edge already read as space,
    // so the section closes a little sooner than the usual rhythm.
    <Section {...SECTIONS.sessions} className="overflow-x-clip pb-[clamp(3.5rem,7vw,6.5rem)]">
      <Wrap className="grid grid-cols-1 gap-6 pt-[clamp(2.5rem,5vw,4.5rem)] lg:grid-cols-2 lg:items-end lg:gap-8">
        <SectionHead title={["Every session", "you ever ran."]} />
        <p className="t-lede max-w-[46ch] lg:justify-self-end">
          <b>One key lists every Claude and Codex session on your disk</b>, started in any terminal on
          any date. Search what you said and what the agent answered, and it opens in a tab, in the
          right folder, resumed by its exact id.
        </p>
      </Wrap>
      <div className="mt-10 lg:mt-14">
        <SessionWall />
      </div>
    </Section>
  );
}
