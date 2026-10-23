import type { Metadata, Viewport } from "next";
import { Geist, Geist_Mono } from "next/font/google";
import { DESCRIPTION, HEADLINE, NAME, SITE_URL, TITLE } from "@/lib/site";
import { ThemeProvider } from "@/components/theme";
import { StructuredData } from "./structured-data";
import "./globals.css";

// Geist for everything you read, Geist Mono for labels, keys, numbers and
// the terminal inside drawings of the app.
const sans = Geist({
  variable: "--font-geist-sans",
  subsets: ["latin"],
});

const mono = Geist_Mono({
  variable: "--font-geist-mono",
  subsets: ["latin"],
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
    title: `kennel: ${HEADLINE}`,
    description: DESCRIPTION,
  },
  twitter: {
    card: "summary_large_image",
    title: `kennel: ${HEADLINE}`,
    description: DESCRIPTION,
    creator: "@xevrion_the1",
  },
};

export const viewport: Viewport = {
  themeColor: "#000000",
  colorScheme: "dark light",
};

export default function RootLayout({ children }: LayoutProps<"/">) {
  return (
    <html
      lang="en"
      className={`${sans.variable} ${mono.variable}`}
      suppressHydrationWarning
    >
      <body className="min-h-dvh overflow-x-clip">
        <noscript>
          <style>{`.reveal,.rise-line>span{opacity:1!important;transform:none!important}`}</style>
        </noscript>
        <ThemeProvider>{children}</ThemeProvider>
        <StructuredData />
      </body>
    </html>
  );
}
