import { FAQ } from "@/components/sections/faq";
import { VERSION } from "@/lib/release";
import { REPO } from "@/lib/sections";
import { DEFINITION, DESCRIPTION, NAME, SITE_URL } from "@/lib/site";

// What search engines and AI answers read about kennel, as schema.org data.
// It only states what the page itself shows: the app, the site and the repo
// as one thing (sameAs), who made it, and the questions answered on the
// page, word for word. No rating: kennel has none to show.

const id = (name: string) => `${SITE_URL}/#${name}`;

const graph = {
  "@context": "https://schema.org",
  "@graph": [
    {
      "@type": "SoftwareApplication",
      "@id": id("app"),
      name: NAME,
      description: DEFINITION,
      url: SITE_URL,
      applicationCategory: "DeveloperApplication",
      applicationSubCategory: "Terminal for coding agents",
      operatingSystem: "Linux, macOS, Windows",
      softwareVersion: VERSION,
      offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
      license: "https://opensource.org/license/mit",
      isAccessibleForFree: true,
      codeRepository: REPO,
      downloadUrl: `${REPO}/releases/latest`,
      installUrl: `${SITE_URL}/#install`,
      releaseNotes: `${REPO}/releases/tag/v${VERSION}`,
      image: `${SITE_URL}/opengraph-image`,
      screenshot: {
        "@type": "ImageObject",
        url: `${SITE_URL}/hero.png`,
        width: 1440,
        height: 900,
        caption: "kennel on Linux: a sidebar of tabs in folders, a shell tab open",
      },
      sameAs: [REPO],
      author: { "@id": id("author") },
      publisher: { "@id": id("org") },
    },
    {
      "@type": "Person",
      "@id": id("author"),
      name: "Yash Bavadiya",
      url: "https://github.com/xevrion",
    },
    {
      "@type": "Organization",
      "@id": id("org"),
      name: NAME,
      url: SITE_URL,
      logo: { "@type": "ImageObject", url: `${SITE_URL}/icon-512.png`, width: 512, height: 512 },
      sameAs: [REPO],
      founder: { "@id": id("author") },
    },
    {
      "@type": "WebSite",
      "@id": id("site"),
      name: NAME,
      url: SITE_URL,
      description: DESCRIPTION,
      inLanguage: "en",
      publisher: { "@id": id("org") },
      about: { "@id": id("app") },
    },
    {
      "@type": "FAQPage",
      "@id": id("faq"),
      url: `${SITE_URL}/#faq`,
      mainEntity: FAQ.map((f) => ({
        "@type": "Question",
        name: f.q,
        acceptedAnswer: { "@type": "Answer", text: f.a },
      })),
    },
  ],
};

export function StructuredData() {
  return (
    <script
      type="application/ld+json"
      // The data is ours and static; < is escaped so no string can close the tag.
      dangerouslySetInnerHTML={{ __html: JSON.stringify(graph).replace(/</g, "\\u003c") }}
    />
  );
}
