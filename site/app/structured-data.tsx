import { FAQ } from "@/components/sections/faq";
import { REPO } from "@/lib/sections";
import { DEFINITION, NAME, SITE_URL } from "@/lib/site";

// What search engines and AI answers read about kennel, as schema.org data.
// It only states what the page itself shows: the app, the site and the repo
// as one thing (sameAs), who made it, and the questions answered on the page.

const graph = {
  "@context": "https://schema.org",
  "@graph": [
    {
      "@type": "SoftwareApplication",
      "@id": `${SITE_URL}/#app`,
      name: NAME,
      description: DEFINITION,
      url: SITE_URL,
      applicationCategory: "DeveloperApplication",
      operatingSystem: "Linux, macOS, Windows",
      offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
      license: "https://opensource.org/license/mit",
      isAccessibleForFree: true,
      codeRepository: REPO,
      downloadUrl: `${REPO}/releases/latest`,
      image: `${SITE_URL}/opengraph-image`,
      sameAs: [REPO],
      author: { "@id": `${SITE_URL}/#author` },
    },
    {
      "@type": "Person",
      "@id": `${SITE_URL}/#author`,
      name: "Yash Bavadiya",
      url: "https://github.com/xevrion",
    },
    {
      "@type": "WebSite",
      "@id": `${SITE_URL}/#site`,
      name: NAME,
      url: SITE_URL,
      about: { "@id": `${SITE_URL}/#app` },
    },
    {
      "@type": "FAQPage",
      "@id": `${SITE_URL}/#faq`,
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
