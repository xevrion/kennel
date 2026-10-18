import type { Metadata, Viewport } from "next";
import { Geist, Geist_Mono } from "next/font/google";
import { THEMES } from "@/lib/themes";
import { THEME_KEY } from "@/lib/apply-theme";
import "./globals.css";

const geistSans = Geist({
  variable: "--font-geist-sans",
  subsets: ["latin"],
});

const geistMono = Geist_Mono({
  variable: "--font-geist-mono",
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
  themeColor: "#181825",
};

// Puts a theme picked on an earlier visit on before the first paint, so the
// page never flashes kennel dark first.
const restore = `try{var t=${JSON.stringify(
  Object.fromEntries(THEMES.map((t) => [t.id, t])),
)}[localStorage.getItem("${THEME_KEY}")];if(t){var r=document.documentElement,s=r.style;s.setProperty("--k-page",t.dark?"color-mix(in oklab, "+t.bgAlt+" 72%, black)":t.bgAlt);s.setProperty("--k-bg",t.bg);s.setProperty("--k-bg-alt",t.bgAlt);s.setProperty("--k-fg",t.fg);s.setProperty("--k-muted",t.muted);s.setProperty("--k-accent",t.accent);s.setProperty("--k-ok",t.ok);s.setProperty("--k-warn",t.warn);s.setProperty("--k-danger",t.danger);s.setProperty("--k-blue",t.blue);s.colorScheme=t.dark?"dark":"light";r.dataset.theme=t.id}}catch(e){}`;

export default function RootLayout({ children }: LayoutProps<"/">) {
  return (
    <html
      lang="en"
      className={`${geistSans.variable} ${geistMono.variable}`}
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
