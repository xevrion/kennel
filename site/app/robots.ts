import type { MetadataRoute } from "next";
import { SITE_URL } from "@/lib/site";

// Built once, into the static site.
export const dynamic = "force-static";

// Every search engine and AI search crawler is welcome: the page exists to
// be found, and answer engines (ChatGPT, Perplexity, Claude, Copilot) can
// only cite what they can read.
export default function robots(): MetadataRoute.Robots {
  return {
    rules: [{ userAgent: "*", allow: "/" }],
    sitemap: `${SITE_URL}/sitemap.xml`,
    host: SITE_URL,
  };
}
