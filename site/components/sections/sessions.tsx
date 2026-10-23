import { SessionWall } from "@/components/session-wall";
import { Dashes, Section, Wrap } from "@/components/ui/frame";
import { SectionHead } from "@/components/ui/section-head";
import { SECTIONS } from "@/lib/sections";

// 03 Sessions (DESIGN.md): every session on disk, one key away. The wall
// is a band of lanes from rail to rail; you can search it.
export function Sessions() {
  return (
    <Section {...SECTIONS.sessions} className="overflow-x-clip pb-[clamp(3rem,6vw,5rem)]">
      <Wrap className="pt-[clamp(2.5rem,5vw,4.5rem)]">
        <SectionHead
          title={["Every session", "you ever ran."]}
          lede={<>One key searches every Claude and Codex session on your disk, and opens it right where it left off.</>}
        />
        {/* The band reaches the rails: the Wrap's padding, taken back. The
            phone's field sits above the wall, inside the band. */}
        <div className="relative -mx-5 mt-14 sm:-mx-8">
          <Dashes />
          <div className="max-sm:pt-6">
            <SessionWall />
          </div>
          <Dashes />
        </div>
      </Wrap>
    </Section>
  );
}
