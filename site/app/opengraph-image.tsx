import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { ImageResponse } from "next/og";
import { HEADLINE, SITE_URL } from "@/lib/site";

// The card a link to kennel shows on X, Discord, Slack and in search: the
// night wall, the headline with its porchlight full stop, and the address.
// Built once at build time, in the brand's own type (assets/fonts, OFL).

// Built once, into the static site.
export const dynamic = "force-static";

export const alt = `kennel: ${HEADLINE}`;
export const size = { width: 1200, height: 630 };
export const contentType = "image/png";

const NIGHT = "#0c0c0d";
const CHALK = "#edece7";
const ASH = "#a4a39d";
const SMOKE = "#7f7e78";
const PORCH = "#ffa21a";

// A few lit panes on the wall, by column and row, so the card has the
// site's light without a photo.
const WALL = `data:image/svg+xml;base64,${Buffer.from(
  "<svg xmlns='http://www.w3.org/2000/svg' width='1200' height='630'><defs><pattern id='p' width='20' height='17' patternUnits='userSpaceOnUse'><rect x='0.5' y='0.5' width='11' height='8' rx='2' fill='none' stroke='rgb(237,236,231)' stroke-opacity='0.07'/></pattern></defs><rect width='1200' height='630' fill='url(#p)'/></svg>",
).toString("base64")}`;

const LIT: [number, number, string][] = [
  // Clear of the words, so no light sits under a letter.
  [44, 2, CHALK],
  [47, 5, CHALK],
  [41, 9, CHALK],
  [50, 12, PORCH],
  [55, 16, CHALK],
  [52, 20, CHALK],
  [57, 26, CHALK],
  [2, 35, CHALK],
];

export default async function Image() {
  const [display, mono, icon] = await Promise.all([
    readFile(join(process.cwd(), "assets/fonts/FunnelDisplay-Medium.ttf")),
    readFile(join(process.cwd(), "assets/fonts/MartianMono-Regular.ttf")),
    readFile(join(process.cwd(), "public/kennel.svg"), "utf8"),
  ]);
  const iconSrc = `data:image/svg+xml;base64,${Buffer.from(icon).toString("base64")}`;
  const host = new URL(SITE_URL).host;

  return new ImageResponse(
    (
      <div style={{ width: "100%", height: "100%", display: "flex", position: "relative", background: NIGHT }}>
        {/* The wall: pane outlines, 12 by 9 on a 20 by 17 grid, as on the
            site. The renderer has no CSS backgrounds, so it is an SVG. */}
        <img src={WALL} width={1200} height={630} alt="" style={{ position: "absolute", left: 0, top: 0 }} />
        {LIT.map(([c, r, color]) => (
          <div
            key={`${c}-${r}`}
            style={{
              position: "absolute",
              left: c * 20,
              top: r * 17,
              width: 12,
              height: 9,
              borderRadius: 2,
              background: color,
              opacity: color === PORCH ? 0.9 : 0.28,
            }}
          />
        ))}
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
            <span style={{ fontFamily: "Funnel Display", fontSize: 40, color: CHALK, letterSpacing: "-0.01em" }}>
              kennel
            </span>
          </div>
          <div style={{ display: "flex", flexDirection: "column" }}>
            <div
              style={{
                display: "flex",
                flexDirection: "column",
                fontFamily: "Funnel Display",
                fontSize: 84,
                lineHeight: 1,
                letterSpacing: "-0.02em",
                color: CHALK,
              }}
            >
              {/* Three lines, as the page's headline, so the lit panes on the
                  right stay clear of the words. */}
              <span>Know what</span>
              <span>every agent did,</span>
              {/* The full stop is the porchlight, on the last word. */}
              <span style={{ display: "flex", alignItems: "flex-end" }}>
                and take it back
                <span
                  style={{ width: 18, height: 18, borderRadius: 9, background: PORCH, marginLeft: 6, marginBottom: 14 }}
                />
              </span>
            </div>
            <div style={{ display: "flex", marginTop: 30, fontFamily: "Funnel Display", fontSize: 30, color: ASH }}>
              Undo, ask, brake. Every agent CLI, in one window.
            </div>
          </div>
          <div style={{ display: "flex", justifyContent: "space-between", fontFamily: "Martian Mono", fontSize: 22 }}>
            <span style={{ color: SMOKE }}>free and open source · linux · macos and windows in testing</span>
            <span style={{ color: CHALK }}>{host}</span>
          </div>
        </div>
      </div>
    ),
    {
      ...size,
      fonts: [
        { name: "Funnel Display", data: display, weight: 500, style: "normal" },
        { name: "Martian Mono", data: mono, weight: 400, style: "normal" },
      ],
    },
  );
}
