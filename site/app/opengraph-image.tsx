import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { ImageResponse } from "next/og";
import { HEADLINE, SITE_URL } from "@/lib/site";

// The card a link to kennel shows on X, Discord, Slack and in search: the
// headline on plain black and the address. Built once at build time, in
// Geist (assets/fonts, OFL).

// Built once, into the static site.
export const dynamic = "force-static";

export const alt = `kennel: ${HEADLINE}`;
export const size = { width: 1200, height: 630 };
export const contentType = "image/png";

const NIGHT = "#000000";
const CHALK = "#fafafa";
const ASH = "#a1a1a1";
const SMOKE = "#737373";

export default async function Image() {
  const [display, mono, icon] = await Promise.all([
    readFile(join(process.cwd(), "assets/fonts/Geist-Medium.ttf")),
    readFile(join(process.cwd(), "assets/fonts/GeistMono-Regular.ttf")),
    readFile(join(process.cwd(), "public/kennel.svg"), "utf8"),
  ]);
  const iconSrc = `data:image/svg+xml;base64,${Buffer.from(icon).toString("base64")}`;
  const host = new URL(SITE_URL).host;

  return new ImageResponse(
    (
      <div style={{ width: "100%", height: "100%", display: "flex", position: "relative", background: NIGHT }}>
        <div
          style={{
            position: "relative",
            display: "flex",
            flexDirection: "column",
            justifyContent: "space-between",
            padding: "64px 72px",
            width: "100%",
            height: "100%",
          }}
        >
          <div style={{ display: "flex", alignItems: "center", gap: 18 }}>
            <img src={iconSrc} width={56} height={56} alt="" />
            <span style={{ fontFamily: "Geist", fontSize: 40, color: CHALK, letterSpacing: "-0.01em" }}>
              kennel
            </span>
          </div>
          <div style={{ display: "flex", flexDirection: "column" }}>
            <div
              style={{
                display: "flex",
                flexDirection: "column",
                fontFamily: "Geist",
                fontSize: 84,
                lineHeight: 1,
                letterSpacing: "-0.04em",
                color: CHALK,
              }}
            >
              {/* Three lines, as the page's headline. */}
              <span>Every coding agent,</span>
              <span>one window.</span>
              {/* The full stop is a dot, as on the page. */}
              <span style={{ display: "flex", alignItems: "flex-end" }}>
                Close it, they come back
                <span
                  style={{ width: 18, height: 18, borderRadius: 9, background: CHALK, marginLeft: 6, marginBottom: 14 }}
                />
              </span>
            </div>
            <div style={{ display: "flex", marginTop: 30, fontFamily: "Geist", fontSize: 30, color: ASH }}>
              Native tabs that survive a restart. Undo what an agent did.
            </div>
          </div>
          <div style={{ display: "flex", justifyContent: "space-between", fontFamily: "Geist Mono", fontSize: 22 }}>
            <span style={{ color: SMOKE }}>free and open source · linux · macos · windows</span>
            <span style={{ color: CHALK }}>{host}</span>
          </div>
        </div>
      </div>
    ),
    {
      ...size,
      fonts: [
        { name: "Geist", data: display, weight: 500, style: "normal" },
        { name: "Geist Mono", data: mono, weight: 400, style: "normal" },
      ],
    },
  );
}
