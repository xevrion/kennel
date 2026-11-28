/* eslint-disable @next/next/no-img-element -- next/og draws a plain <img>; next/image has no meaning there. */
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { ImageResponse } from "next/og";

// The card a link to kennel shows in chat apps, on social sites and in
// search: the wordmark, the headline and the top of the app's window, on a
// still frame of the hero's silk. Built once at build time, in Geist
// (assets/fonts, OFL). The window is drawn here the way the hero draws it
// (components/hero/data.ts, components/ui/marks.tsx), in the app's dark
// theme, so a preview shows the real thing, not a mock of a mock.
// assets/og/silk.png is one frame of components/hero/silk.tsx at 1200x630,
// taken from the page with everything else hidden.

const read = (p: string) => readFile(join(process.cwd(), p));

// The page's colors (globals.css, BRAND.md) and the app's dark theme.
const C = {
  night: "#000000",
  chalk: "#fafafa",
  ash: "#a1a1a1",
  side: "#0e0e0f",
  pane: "#141415",
  raised: "#1d1d1d",
  selected: "#272627",
  fg: "#edece7",
  muted: "#a4a39d",
  asleep: "#7e7e7c",
  line: "rgba(237,236,231,0.08)",
  border: "rgba(237,236,231,0.12)",
  working: "#f6f1e4",
  warn: "#ffa21a",
  ok: "#7ed9a0",
};

type Status = "working" | "waiting" | "running" | "asleep";
type Agent = "claude" | "codex" | "shell";

// The app's spinner, spoke by spoke (marks.tsx).
const SPOKES = [
  [10, 4.5, 10, 1, 1],
  [7.25, 5.24, 5.5, 2.21, 0.93],
  [5.24, 7.25, 2.21, 5.5, 0.86],
  [4.5, 10, 1, 10, 0.8],
  [5.24, 12.75, 2.21, 14.5, 0.73],
  [7.25, 14.76, 5.5, 17.79, 0.66],
  [10, 15.5, 10, 19, 0.59],
  [12.75, 14.76, 14.5, 17.79, 0.52],
  [14.76, 12.75, 17.79, 14.5, 0.45],
  [15.5, 10, 19, 10, 0.39],
  [14.76, 7.25, 17.79, 5.5, 0.32],
  [12.75, 5.24, 14.5, 2.21, 0.25],
] as const;

function Mark({ status, px = 12 }: { status: Status; px?: number }) {
  const box = { width: px, height: px, display: "flex", alignItems: "center", justifyContent: "center" } as const;
  if (status === "working")
    return (
      <svg viewBox="0 0 20 20" width={px} height={px} fill="none" stroke={C.working} strokeWidth={2} strokeLinecap="round">
        {SPOKES.map(([x1, y1, x2, y2, o]) => (
          <path key={`${x1},${y1}`} d={`M${x1} ${y1}L${x2} ${y2}`} strokeOpacity={o} />
        ))}
      </svg>
    );
  if (status === "waiting")
    return (
      <div style={box}>
        <div
          style={{
            width: px,
            height: px,
            borderRadius: px,
            border: `1.5px solid ${C.warn}`,
            display: "flex",
            alignItems: "center",
            justifyContent: "center",
          }}
        >
          <div style={{ width: px * 0.36, height: px * 0.36, borderRadius: px, background: C.warn }} />
        </div>
      </div>
    );
  if (status === "running")
    return (
      <div style={box}>
        <div style={{ width: px * 0.56, height: px * 0.56, borderRadius: px, background: C.muted }} />
      </div>
    );
  return (
    <div style={box}>
      <div style={{ width: px * 0.8, height: px * 0.8, borderRadius: px, border: `1.5px solid ${C.asleep}` }} />
    </div>
  );
}

function Glyph({ agent, color }: { agent: Agent; color: string }) {
  const d = {
    claude: "M7 1.5v11M2.24 4.25l9.52 5.5M2.24 9.75l9.52-5.5",
    codex: "M7 1.75 12.25 7 7 12.25 1.75 7z",
    shell:
      "M7 1.25v11.5M9.75 4.1C9.5 3.2 8.4 2.75 7 2.75c-1.6 0-2.75.75-2.75 2S5.4 6.5 7 7s2.75 1 2.75 2.25S8.6 11.25 7 11.25c-1.45 0-2.55-.5-2.8-1.4",
  }[agent];
  return (
    <svg viewBox="0 0 14 14" width={13} height={13} fill="none" stroke={color} strokeWidth={1.5} strokeLinecap="round" strokeLinejoin="round">
      <path d={d} />
    </svg>
  );
}

// The hero's tabs as the page first shows them, with "hero copy" at the
// moment it asks which headline to use.
type Row = { name: string; status: Status; agent: Agent; when?: string; changes?: boolean; selected?: boolean };
const SIDEBAR: { folder?: string; rows: Row[] }[] = [
  {
    folder: "api",
    rows: [
      { name: "fix login 500", status: "working", agent: "claude", when: "4m", changes: true, selected: true },
      { name: "rate limiter", status: "asleep", agent: "codex" },
    ],
  },
  {
    folder: "site",
    rows: [
      { name: "hero copy", status: "waiting", agent: "claude", when: "38s" },
      { name: "dark mode", status: "asleep", agent: "claude" },
    ],
  },
  {
    rows: [
      { name: "release notes", status: "running", agent: "codex" },
      { name: "dotfiles", status: "asleep", agent: "shell" },
    ],
  },
];

// fix login 500's first lines (data.ts).
type Line = { k: "you" | "agent" | "tool" | "out" | "more"; t: string };
const LINES: Line[] = [
  { k: "you", t: "login returns 500 when the email has a plus sign in it" },
  { k: "agent", t: "I'll check how the email is parsed before the lookup." },
  { k: "tool", t: 'Search(pattern: "decode", path: "src/auth")' },
  { k: "out", t: "Found 3 files" },
  { k: "tool", t: "Read(src/auth/login.rs)" },
  { k: "out", t: "Read 84 lines" },
  { k: "tool", t: "Read(src/auth/email.rs)" },
  { k: "out", t: "Read 41 lines" },
  { k: "agent", t: "The form parser already decodes the email, and normalize_email" },
  { k: "more", t: 'decodes it again, so "+" turns into a space and the lookup fails.' },
];

function SidebarRow({ row, width }: { row: Row; width: number }) {
  const asleep = row.status === "asleep";
  return (
    <div
      style={{
        display: "flex",
        alignItems: "center",
        width,
        height: 34,
        padding: "0 12px",
        borderRadius: 8,
        background: row.selected ? C.selected : "transparent",
        color: asleep ? C.asleep : C.fg,
        fontSize: 14,
      }}
    >
      <div style={{ display: "flex", width: 20 }}>{asleep ? null : <Mark status={row.status} />}</div>
      <span style={{ display: "flex", flex: 1 }}>{row.name}</span>
      {row.when ? <span style={{ color: C.muted, fontSize: 12.5, marginRight: 8 }}>{row.when}</span> : null}
      {row.changes ? (
        <div style={{ width: 4, height: 4, borderRadius: 4, background: C.muted, marginRight: 8 }} />
      ) : null}
      <Glyph agent={row.agent} color={asleep ? C.asleep : C.muted} />
    </div>
  );
}

function Window() {
  return (
    <div
      style={{
        display: "flex",
        width: 1000,
        height: 420,
        borderRadius: 16,
        background: C.side,
        border: `1px solid ${C.border}`,
        borderTop: "1px solid rgba(237,236,231,0.2)",
        boxShadow: "0 0 0 1px rgba(0,0,0,0.6), 0 -20px 80px rgba(0,0,0,0.6)",
        fontFamily: "Geist",
        overflow: "hidden",
      }}
    >
      {/* The sidebar. */}
      <div style={{ display: "flex", flexDirection: "column", width: 272, padding: "14px 8px" }}>
        <div style={{ display: "flex", alignItems: "center", height: 30, padding: "0 12px", marginBottom: 8 }}>
          <span style={{ color: C.fg, fontSize: 15, fontWeight: 500 }}>kennel</span>
          <span style={{ color: C.muted, fontSize: 13.5, marginLeft: 10 }}>1 working</span>
        </div>
        {SIDEBAR.map((group, i) => (
          <div key={i} style={{ display: "flex", flexDirection: "column", marginTop: i === 0 ? 0 : 10 }}>
            {group.folder ? (
              <div style={{ display: "flex", alignItems: "center", height: 30, padding: "0 12px", color: C.fg, fontSize: 13.5 }}>
                <svg viewBox="0 0 12 12" width={10} height={10} fill="none" stroke={C.muted} strokeWidth={1.4} strokeLinecap="round" strokeLinejoin="round" style={{ marginRight: 10 }}>
                  <path d="M3 4.5 6 7.5 9 4.5" />
                </svg>
                <span style={{ flex: 1 }}>{group.folder}</span>
                <span style={{ color: C.muted, fontSize: 12.5 }}>{group.rows.length}</span>
              </div>
            ) : null}
            {group.rows.map((row) => (
              <div key={row.name} style={{ display: "flex", paddingLeft: group.folder ? 14 : 0 }}>
                <SidebarRow row={row} width={group.folder ? 242 : 256} />
              </div>
            ))}
          </div>
        ))}
      </div>
      {/* The pane: an island on the chrome, as in the app. */}
      <div
        style={{
          display: "flex",
          flexDirection: "column",
          flex: 1,
          margin: "8px 8px 0 0",
          borderRadius: "11px 11px 0 0",
          background: C.pane,
          border: `1px solid ${C.line}`,
        }}
      >
        <div
          style={{
            display: "flex",
            alignItems: "center",
            height: 48,
            padding: "0 18px",
            borderBottom: `1px solid ${C.line}`,
            fontSize: 14,
          }}
        >
          <span style={{ color: C.muted }}>api</span>
          <span style={{ color: C.asleep, margin: "0 7px" }}>/</span>
          <span style={{ color: C.fg, fontWeight: 500 }}>fix login 500</span>
          <span style={{ color: C.asleep, fontFamily: "Geist Mono", fontSize: 12.5, marginLeft: 12 }}>~/Coding/api</span>
          <div style={{ display: "flex", alignItems: "center", gap: 7, marginLeft: 14, color: C.muted, fontSize: 13 }}>
            <Mark status="working" px={11} />
            <span>Working</span>
          </div>
        </div>
        <div style={{ display: "flex", flexDirection: "column", padding: "14px 18px", fontFamily: "Geist Mono", fontSize: 13, lineHeight: 1 }}>
          {LINES.map((l, i) => (
            <TermLine key={i} line={l} />
          ))}
        </div>
      </div>
    </div>
  );
}

function TermLine({ line }: { line: Line }) {
  const row = { display: "flex", alignItems: "center", height: 22, whiteSpace: "pre" } as const;
  if (line.k === "you")
    return (
      <div style={{ ...row, height: 28, padding: "0 10px", marginBottom: 4, borderRadius: 4, background: C.raised, color: C.fg }}>
        {`> ${line.t}`}
      </div>
    );
  const dot = (color: string) => (
    <div style={{ display: "flex", width: 16 }}>
      <div style={{ width: 6, height: 6, borderRadius: 6, background: color }} />
    </div>
  );
  if (line.k === "agent")
    return (
      <div style={{ ...row, color: C.fg }}>
        {dot(C.fg)}
        {line.t}
      </div>
    );
  if (line.k === "more") return <div style={{ ...row, color: C.fg, paddingLeft: 16 }}>{line.t}</div>;
  if (line.k === "tool") {
    const at = line.t.indexOf("(");
    return (
      <div style={{ ...row }}>
        {dot(C.ok)}
        <span style={{ color: C.fg }}>{line.t.slice(0, at)}</span>
        <span style={{ color: C.muted }}>{line.t.slice(at)}</span>
      </div>
    );
  }
  return <div style={{ ...row, color: C.muted, paddingLeft: 16 }}>{`└ ${line.t}`}</div>;
}

export async function card({ width, height }: { width: number; height: number }) {
  const [medium, regular, mono, icon, silk] = await Promise.all([
    read("assets/fonts/Geist-Medium.ttf"),
    read("assets/fonts/Geist-Regular.ttf"),
    read("assets/fonts/GeistMono-Regular.ttf"),
    read("public/kennel.svg"),
    read("assets/og/silk.png"),
  ]);
  const src = (mime: string, b: Buffer) => `data:${mime};base64,${b.toString("base64")}`;

  return new ImageResponse(
    (
      <div style={{ display: "flex", position: "relative", width: "100%", height: "100%", background: C.night, fontFamily: "Geist" }}>
        {/* The silk, quieter than on the page, so the words lead. */}
        <img src={src("image/png", silk)} width={1200} height={630} alt="" style={{ position: "absolute", top: -100, left: 0, opacity: 0.9 }} />
        {/* A dark pool behind the words, as the hero has. */}
        <div
          style={{
            position: "absolute",
            top: 0,
            left: 0,
            width: 1200,
            height: 420,
            backgroundImage: "radial-gradient(ellipse 50% 50% at 50% 44%, rgba(0,0,0,0.7), rgba(0,0,0,0))",
          }}
        />
        <div style={{ position: "absolute", top: 54, left: 0, width: 1200, display: "flex", flexDirection: "column", alignItems: "center" }}>
          {/* Wordmark: word = 0.72 x icon, gap = 0.36 x icon (BRAND.md). */}
          <div style={{ display: "flex", alignItems: "center", gap: 14 }}>
            <img src={src("image/svg+xml", icon)} width={40} height={40} alt="" />
            <span style={{ fontSize: 29, fontWeight: 500, color: C.chalk, letterSpacing: "-0.03em" }}>kennel</span>
          </div>
          <div
            style={{
              display: "flex",
              flexDirection: "column",
              alignItems: "center",
              marginTop: 34,
              fontSize: 66,
              fontWeight: 500,
              lineHeight: 1.04,
              letterSpacing: "-0.045em",
              color: C.chalk,
            }}
          >
            <span>Every coding agent, one window.</span>
            {/* The full stop is the porch dot, as on the page. */}
            <span style={{ display: "flex", alignItems: "flex-end" }}>
              Close it, they come back
              <span style={{ width: 12, height: 12, borderRadius: 12, background: C.chalk, marginLeft: 4, marginBottom: 13 }} />
            </span>
          </div>
        </div>
        <div style={{ position: "absolute", top: 344, left: 100, display: "flex" }}>
          <Window />
        </div>
        {/* A shorter card (X's 2:1) is the same card with less of the
            window showing. The window fades into the night at the card's foot. */}
        <div
          style={{
            position: "absolute",
            left: 0,
            bottom: 0,
            width: 1200,
            height: 70,
            backgroundImage: "linear-gradient(to bottom, rgba(0,0,0,0), rgba(0,0,0,0.6))",
          }}
        />
      </div>
    ),
    {
      width,
      height,
      fonts: [
        { name: "Geist", data: regular, weight: 400, style: "normal" },
        { name: "Geist", data: medium, weight: 500, style: "normal" },
        { name: "Geist Mono", data: mono, weight: 400, style: "normal" },
      ],
    },
  );
}
