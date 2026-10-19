import type { Metadata, Viewport } from "next";
import { Funnel_Display, Funnel_Sans, JetBrains_Mono, Martian_Mono } from "next/font/google";
import { DESCRIPTION, NAME, SITE_URL, TITLE } from "@/lib/site";
import { StructuredData } from "./structured-data";
import "./globals.css";

// kennel's type (BRAND.md, "Type"): Funnel Display for headlines, Funnel
// Sans for reading, Martian Mono for labels, keys and numbers, and
// JetBrains Mono only inside drawings of the app, because the app's
// terminal uses it.
const display = Funnel_Display({
  variable: "--font-funnel-display",
  subsets: ["latin"],
});

const sans = Funnel_Sans({
  variable: "--font-funnel-sans",
  subsets: ["latin"],
});

const mono = Martian_Mono({
  variable: "--font-martian",
  subsets: ["latin"],
  axes: ["wdth"],
});

const term = JetBrains_Mono({
  variable: "--font-jetbrains",
  subsets: ["latin"],
  preload: false,
});

// The address and words come from lib/site.ts; the preview image is
// app/opengraph-image.tsx, which Next links for both cards on its own.
export const metadata: Metadata = {
  metadataBase: new URL(SITE_URL),
  title: TITLE,
  description: DESCRIPTION,
  applicationName: NAME,
  alternates: { canonical: "/" },
  openGraph: {
    type: "website",
    url: "/",
    siteName: NAME,
    title: "kennel: your agents, exactly where you left them",
    description: DESCRIPTION,
  },
  twitter: {
    card: "summary_large_image",
    title: "kennel: your agents, exactly where you left them",
    description: DESCRIPTION,
    creator: "@xevrion_the1",
  },
};

export const viewport: Viewport = {
  themeColor: "#0c0c0d",
  colorScheme: "dark",
};

export default function RootLayout({ children }: LayoutProps<"/">) {
  return (
    <html
      lang="en"
      className={`${display.variable} ${sans.variable} ${mono.variable} ${term.variable}`}
    >
      <body className="min-h-dvh overflow-x-clip">
        <noscript>
          <style>{`.reveal,.rise-line>span{opacity:1!important;transform:none!important}`}</style>
        </noscript>
        {children}
        <StructuredData />
      </body>
    </html>
  );
}
