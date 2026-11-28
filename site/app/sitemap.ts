import { execSync } from "node:child_process";
import type { MetadataRoute } from "next";
import { SITE_URL } from "@/lib/site";

// lastmod is the day the page's own files last changed in git, not the day
// of the build: a date that moves on every deploy teaches crawlers to
// ignore it.
function changed(...paths: string[]) {
  try {
    const iso = execSync(`git log -1 --format=%cI -- ${paths.join(" ")}`, {
      encoding: "utf8",
      stdio: ["ignore", "pipe", "ignore"],
    }).trim();
    if (iso) return new Date(iso);
  } catch {}
  return new Date();
}

// Built once, into the static site.
export const dynamic = "force-static";

export default function sitemap(): MetadataRoute.Sitemap {
  return [{ url: SITE_URL, lastModified: changed("app", "components", "lib") }];
}
