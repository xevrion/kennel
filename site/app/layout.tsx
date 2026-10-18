import type { Metadata, Viewport } from "next";
import { Bricolage_Grotesque, Instrument_Sans, JetBrains_Mono } from "next/font/google";
import { THEMES } from "@/lib/themes";
import { THEME_KEY } from "@/lib/apply-theme";
import "./globals.css";

// Headlines in a grotesque with some character, text in a quiet sans, and
// code in JetBrains Mono, the font kennel's own terminal uses.
const display = Bricolage_Grotesque({
  variable: "--font-bricolage",
  subsets: ["latin"],
  axes: ["opsz", "wdth"],
});

const sans = Instrument_Sans({
  variable: "--font-text",
  subsets: ["latin"],
});

const mono = JetBrains_Mono({
  variable: "--font-code",
  subsets: ["latin"],
});

const description =
  "Every Claude Code and Codex session in one native window. Close it, reboot, crash: every tab comes back and resumes its exact session. Free and open source.";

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
  themeColor: "#121215",
};

// Puts a theme picked on an earlier visit on before the first paint, so the
// page never flashes kennel dark first.
const restore = `try{var t=${JSON.stringify(
  Object.fromEntries(THEMES.map((t) => [t.id, t])),
)}[localStorage.getItem("${THEME_KEY}")];if(t){var r=document.documentElement,s=r.style;s.setProperty("--k-page",t.dark?"color-mix(in oklab, "+t.bgAlt+" 72%, black)":t.bgAlt);s.setProperty("--k-bg",t.bg);s.setProperty("--k-bg-alt",t.bgAlt);s.setProperty("--k-fg",t.fg);s.setProperty("--k-muted",t.muted);s.setProperty("--k-accent",t.accent);s.setProperty("--k-working",t.working||t.accent);s.setProperty("--k-ok",t.ok);s.setProperty("--k-warn",t.warn);s.setProperty("--k-danger",t.danger);s.setProperty("--k-blue",t.blue);s.colorScheme=t.dark?"dark":"light";r.dataset.theme=t.id}}catch(e){}`;

export default function RootLayout({ children }: LayoutProps<"/">) {
  return (
    <html
      lang="en"
      className={`${display.variable} ${sans.variable} ${mono.variable}`}
      style={{ colorScheme: "dark" }}
      suppressHydrationWarning
    >
      <head>
        <script dangerouslySetInnerHTML={{ __html: restore }} />
      </head>
      <body className="min-h-dvh overflow-x-clip">{children}</body>
    </html>
  );
}
