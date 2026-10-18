import type { Metadata, Viewport } from "next";
import { Geist, Geist_Mono } from "next/font/google";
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
  themeColor: "#11111b",
};

export default function RootLayout({ children }: LayoutProps<"/">) {
  return (
    <html lang="en" className={`${geistSans.variable} ${geistMono.variable}`}>
      <body className="min-h-dvh">{children}</body>
    </html>
  );
}
