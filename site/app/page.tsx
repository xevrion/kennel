import { NightWall } from "@/components/background/night-wall";
import { PageKeys } from "@/components/page-keys";
import { SiteNav } from "@/components/site-nav";
import { Agents } from "@/components/sections/agents";
import { Details } from "@/components/sections/details";
import { Did } from "@/components/sections/did";
import { Faq } from "@/components/sections/faq";
import { Footer } from "@/components/sections/footer";
import { Hero } from "@/components/sections/hero";
import { Install } from "@/components/sections/install";
import { NeedsYou } from "@/components/sections/needs-you";
import { Numbers } from "@/components/sections/numbers";
import { Restart } from "@/components/sections/restart";
import { Sessions } from "@/components/sections/sessions";
import { Sleep } from "@/components/sections/sleep";
import { Why } from "@/components/sections/why";
import { Rails } from "@/components/ui/frame";

// The page, in order (lib/sections.ts numbers them). DESIGN.md has the plan
// for each section; BRAND.md has the rules they all follow.
export default function Home() {
  return (
    <>
      <NightWall />
      <SiteNav />
      <main className="relative isolate">
        <Rails />
        <Hero />
        <Did />
        <Agents />
        <Sessions />
        <Restart />
        <Sleep />
        <NeedsYou />
        <Why />
        <Details />
        <Numbers />
        <Install />
        <Faq />
      </main>
      <Footer />
      <PageKeys />
    </>
  );
}
