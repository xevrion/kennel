import type { Metadata, Viewport } from "next";
import { Funnel_Display, Funnel_Sans, JetBrains_Mono, Martian_Mono } from "next/font/google";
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

const description =
  "Every Claude Code and Codex session in one native window. Close it, reboot or crash: every tab comes back and resumes its exact session. Free and open source.";

export const metadata: Metadata = {
  title: "kennel: your agents, exactly where you left them",
  description,
  openGraph: {
    title: "kennel",
    description,
    images: [{ url: "/hero.png", width: 1440, height: 900 }],
  },
  twitter: { card: "summary_large_image", title: "kennel", description },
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
      </body>
    </html>
  );
}
