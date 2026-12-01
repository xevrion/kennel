import type { Metadata, Viewport } from "next";
import { Geist, Geist_Mono } from "next/font/google";
import { DESCRIPTION, HEADLINE, KEYWORDS, NAME, SITE_URL, TITLE } from "@/lib/site";
import { ThemeProvider } from "@/components/theme";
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

// The address and words come from lib/site.ts. The images (the link card,
// the X card, the icons and the manifest) are file routes in app/, which
// Next links on its own, so nothing here names their paths.
export const metadata: Metadata = {
  metadataBase: new URL(SITE_URL),
  title: { default: TITLE, template: `%s · ${NAME}` },
  description: DESCRIPTION,
  applicationName: NAME,
  keywords: KEYWORDS,
  category: "developer tools",
  creator: NAME,
  publisher: NAME,
  alternates: { canonical: "/" },
  formatDetection: { telephone: false, email: false, address: false },
  openGraph: {
    type: "website",
    url: "/",
    siteName: NAME,
    locale: "en_US",
    title: `Kennel: ${HEADLINE}`,
    description: DESCRIPTION,
  },
  // No handle: the repo names no account for kennel on X.
  twitter: {
    card: "summary_large_image",
    title: `Kennel: ${HEADLINE}`,
    description: DESCRIPTION,
  },
};

// The page is dark unless you switch it (components/theme.tsx ignores the
// system's setting), so the browser's chrome is night black either way.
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
      </body>
    </html>
  );
}
