import type { MetadataRoute } from "next";
import { SITE_URL } from "@/lib/site";

// Built once, into the static site.
export const dynamic = "force-static";

// Every search engine and AI crawler is welcome, named or not: the page
// exists to be found, and an answer engine can only cite what it can read.
// llms.txt is the short version written for them.
export default function robots(): MetadataRoute.Robots {
  return {
    rules: [{ userAgent: "*", allow: "/", disallow: "/_not-found" }],
    sitemap: `${SITE_URL}/sitemap.xml`,
  };
}
