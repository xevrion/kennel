import type { Metadata } from "next";
import { PageKeys } from "@/components/page-keys";
import { SiteNav } from "@/components/site-nav";
import { Agents } from "@/components/sections/agents";
import { Details } from "@/components/sections/details";
import { Did } from "@/components/sections/did";
import { Faq } from "@/components/sections/faq";
import { Footer } from "@/components/sections/footer";
import { GetKennel } from "@/components/sections/get-kennel";
import { Hero } from "@/components/sections/hero";
import { Install } from "@/components/sections/install";
import { NeedsYou } from "@/components/sections/needs-you";
import { Numbers } from "@/components/sections/numbers";
import { Restart } from "@/components/sections/restart";
import { Sessions } from "@/components/sections/sessions";
import { SideBySide } from "@/components/sections/side-by-side";
import { Sleep } from "@/components/sections/sleep";
import { Rails } from "@/components/ui/frame";
import { StructuredData } from "./structured-data";

// Search may show the page's pictures large and quote as much of it as it
// likes. Here and not in the layout, so the 404 stays noindex alone.
export const metadata: Metadata = {
  robots: {
    index: true,
    follow: true,
    googleBot: {
      index: true,
      follow: true,
      "max-image-preview": "large",
      "max-snippet": -1,
      "max-video-preview": -1,
    },
  },
};

// The page, in order (lib/sections.ts numbers them). DESIGN.md has the plan
// for each section; BRAND.md has the rules they all follow.
export default function Home() {
  return (
    <>
      <SiteNav />
      <main className="relative isolate">
        <Rails />
        <Hero />
        <Agents />
        <Sessions />
        <Restart />
        <Sleep />
        <NeedsYou />
        <Did />
        <SideBySide />
        <Details />
        <Numbers />
        <Install />
        <Faq />
        <GetKennel />
      </main>
      <Footer />
      <PageKeys />
      {/* The schema.org data is about this page, so only it carries it,
          not the 404. */}
      <StructuredData />
    </>
  );
}
