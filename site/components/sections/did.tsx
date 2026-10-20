import { Section, Wrap } from "@/components/ui/frame";
import { Keys } from "@/components/ui/keys";
import { SectionHead } from "@/components/ui/section-head";
import { SECTIONS } from "@/lib/sections";

// 01 Take it back: the three things kennel is built around, side by side.
// Each panel is a sketch of the app's own surface for it (drawn in the
// app's terminal font, as the window demo is), what it does, and what it
// doesn't cover, said plainly under a hairline. Nothing here moves: the
// sketches are still frames, so the words carry the section.

function Sketch({ children }: { children: React.ReactNode }) {
  return (
    <div className="rounded-(--radius-control) bg-app-bg px-4 py-3.5 font-term text-[12px] leading-[1.7] text-app-fg shadow-[inset_0_0_0_1px_var(--rule)]">
      {children}
    </div>
  );
}

// The timeline's copy row and its restore, as undo shows them.
function UndoSketch() {
  return (
    <Sketch>
      <div className="flex justify-between gap-3">
        <span className="text-chalk">01:44</span>
        <span className="text-app-muted">now</span>
      </div>
      <div className="text-app-muted">before claude in api-fix started</div>
      <div>
        <span className="text-app-muted">1 changed · </span>
        <span className="text-flare">3 deleted</span>
        <span className="text-app-muted"> · 1 new</span>
      </div>
      <div className="mt-2.5 flex items-center justify-between gap-3 border-t border-app-line pt-2.5">
        <span className="text-app-muted">src/ brought back</span>
        <span className="rounded-(--radius-key) bg-chalk/10 px-2 text-chalk">restore 4 files</span>
      </div>
    </Sketch>
  );
}

// A line, the session that wrote it, and the question typed into it.
function AskSketch() {
  return (
    <Sketch>
      <div className="text-chalk">src/upload.rs:42</div>
      <div className="text-app-muted">claude · 2 days ago · exact</div>
      <div className="truncate text-app-muted">&ldquo;retry the upload with backoff&rdquo;</div>
      <div className="mt-2.5 truncate border-t border-app-line pt-2.5">
        <span className="text-pilot">&gt; </span>
        Why did you write src/upload.rs:42?
      </div>
    </Sketch>
  );
}

// Each tab's share of the 5-hour window, and the brake on one of them.
function BrakeSketch() {
  const rows = [
    { name: "api-fix", share: 18, brake: 20 },
    { name: "site", share: 9 },
    { name: "docs", share: 4 },
  ];
  return (
    <Sketch>
      <div className="flex items-center gap-3">
        <span className="w-14 flex-none text-chalk">5h</span>
        <span className="relative h-1 flex-1 rounded-full bg-app-line">
          <span className="absolute inset-y-0 left-0 w-[42%] rounded-full bg-lamp/80" />
        </span>
        <span className="w-9 flex-none text-right text-chalk">42%</span>
      </div>
      {rows.map((r) => (
        <div key={r.name} className="flex items-center gap-3">
          <span className="w-14 flex-none truncate text-app-muted">{r.name}</span>
          <span className="relative h-1 flex-1">
            <span className="absolute inset-y-0 left-0 rounded-full bg-ash/60" style={{ width: `${r.share * 2}%` }} />
            {r.brake && (
              <span
                className="absolute -inset-y-1 w-px bg-chalk"
                style={{ left: `${r.brake * 2}%` }}
                aria-label={`brake at ${r.brake}%`}
              />
            )}
          </span>
          <span className="w-9 flex-none text-right text-app-muted">{r.share}%</span>
        </div>
      ))}
      <div className="mt-2.5 border-t border-app-line pt-2.5 text-app-muted">
        brake on api-fix at <span className="text-chalk">20%</span>
      </div>
    </Sketch>
  );
}

const THREE = [
  {
    keys: "alt+shift+u",
    title: "Undo what an agent did",
    sketch: <UndoSketch />,
    text: "An rm -rf, a git reset --hard, a file emptied. Before an agent tab works, kennel keeps a copy of its folder, so you can see what changed since, preview exactly what a restore will do, and bring the files back. The restore can be undone too.",
    limits: "Covers the files under the tab's folder that git doesn't ignore, up to 50 MB each. Not databases, and nothing outside the folder.",
  },
  {
    keys: "alt+shift+y",
    title: "Ask who wrote a line",
    sketch: <AskSketch />,
    text: "Point at a line and kennel finds the Claude Code or Codex session that wrote it, when, and what you had asked, from the transcripts already on your disk. One click opens that exact session with the question typed in.",
    limits: "Works on code written before kennel was installed. When it isn't sure, it says unknown instead of guessing.",
  },
  {
    keys: null,
    title: "Brake the tab eating your limit",
    sketch: <BrakeSketch />,
    text: "Every tab shows its share of your 5-hour and weekly use, so the one burning it is plain. Set a brake on a tab, or one for while you're away, and kennel stops that tab at its share: esc first, then sleep. Waking it resumes the same session.",
    limits: "Shares come from each session's own token counts. Sessions from before kennel last started aren't counted.",
  },
] as const;

export function Did() {
  return (
    <Section {...SECTIONS.did} className="pb-[clamp(5rem,9vw,8.5rem)]">
      <Wrap className="pt-[clamp(2.5rem,5vw,4.5rem)]">
        <SectionHead
          title={["Undo, ask,", "brake."]}
          lede={
            <>
              <b>kennel reads every Claude Code and Codex session on your machine, so it knows what each agent did.</b>{" "}
              These three stand on that, with no hooks and nothing installed into your agents.
            </>
          }
        />
        <ul className="mt-14 grid grid-cols-1 gap-5 lg:grid-cols-3">
          {THREE.map((f) => (
            <li key={f.title} className="panel flex flex-col p-5 sm:p-6">
              {f.sketch}
              <div className="mt-6 flex items-center justify-between gap-3">
                <h3 className="t-title text-[17px] text-chalk">{f.title}</h3>
                {f.keys ? (
                  <Keys keys={f.keys} />
                ) : (
                  <span className="t-small text-smoke">tab menu</span>
                )}
              </div>
              <p className="t-small mt-2.5 mb-5">{f.text}</p>
              <p className="t-small mt-auto border-t border-rule pt-4 text-smoke">{f.limits}</p>
            </li>
          ))}
        </ul>
      </Wrap>
    </Section>
  );
}
