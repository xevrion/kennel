import { Section, Wrap } from "@/components/ui/frame";
import { Keys } from "@/components/ui/keys";
import { SectionHead } from "@/components/ui/section-head";
import { REPO, SECTIONS } from "@/lib/sections";

// 11 Questions: the heading stays put on wide screens while the list
// scrolls. Each answer opens with the height animation from globals.css
// (::details-content) and fades in under it; the plus turns into a cross.
// `text` is the same answer as plain words, for the page's FAQ structured
// data (app/structured-data.tsx), which answer engines read; it must say
// exactly what the visible answer says.
export const FAQ: { q: string; a: React.ReactNode; text?: string }[] = [
  {
    q: "How does kennel resume a Claude Code session after a restart?",
    a: (
      <>
        kennel saves each tab&rsquo;s session id the moment it changes. When kennel opens again, every tab comes
        back asleep and wakes into its own session with <span className="t-code text-chalk/90">claude --resume</span>{" "}
        or <span className="t-code text-chalk/90">codex resume</span> and the session&rsquo;s id, in the folder it
        was started in, so the resume always finds it.
      </>
    ),
    text: "kennel saves each tab's session id the moment it changes. When kennel opens again, every tab comes back asleep and wakes into its own session with claude --resume or codex resume and the session's id, in the folder it was started in, so the resume always finds it.",
  },
  {
    q: "Where does Claude Code keep its sessions?",
    a: (
      <>
        Claude Code saves each session as a file in <span className="t-code text-chalk/90">~/.claude/projects</span>,
        in a folder named after the project&rsquo;s path, and Codex in{" "}
        <span className="t-code text-chalk/90">~/.codex/sessions</span>, by date. That is why{" "}
        <span className="t-code text-chalk/90">claude --resume</span> only finds a session from the folder it ran in.{" "}
        <Keys keys="alt+g" /> in kennel lists every one, from any folder, terminal and date.
      </>
    ),
    text: "Claude Code saves each session as a file in ~/.claude/projects, in a folder named after the project's path, and Codex in ~/.codex/sessions, by date. That is why claude --resume only finds a session from the folder it ran in. alt+g in kennel lists every one, from any folder, terminal and date.",
  },
  {
    q: "Does kennel change my Claude or Codex settings?",
    a: (
      <>
        No. kennel never writes to <span className="t-code text-chalk/90">~/.claude</span> or{" "}
        <span className="t-code text-chalk/90">~/.codex</span>, installs no hooks and never reads your login. Working
        and waiting come from what the CLIs already print.
      </>
    ),
    text: "No. kennel never writes to ~/.claude or ~/.codex, installs no hooks and never reads your login. Working and waiting come from what the CLIs already print.",
  },
  {
    q: "Can kennel undo what an agent deleted?",
    a: (
      <>
        Yes, for the files in the tab&rsquo;s folder. Before an agent tab works, kennel keeps a copy of its folder, so
        after an <span className="t-code text-chalk/90">rm -rf</span>, a{" "}
        <span className="t-code text-chalk/90">git reset --hard</span> or an emptied file,{" "}
        <Keys keys="alt+shift+u" /> shows what changed and brings the files back, with a preview first. The restore
        can be undone too. It covers the files git doesn&rsquo;t ignore, up to 50 MB each; not databases, and
        nothing outside the folder.
      </>
    ),
    text: "Yes, for the files in the tab's folder. Before an agent tab works, kennel keeps a copy of its folder, so after an rm -rf, a git reset --hard or an emptied file, alt+shift+u shows what changed and brings the files back, with a preview first. The restore can be undone too. It covers the files git doesn't ignore, up to 50 MB each; not databases, and nothing outside the folder.",
  },
  {
    q: "How does kennel know which agent wrote a line?",
    a: (
      <>
        Claude Code and Codex record every edit in their own session files. kennel reads those, replays the edits
        against the file as it is now, and names the session that wrote each line, with when and what you had asked.{" "}
        <Keys keys="alt+shift+y" /> opens that session with the question typed in;{" "}
        <span className="t-code text-chalk/90">kennel-desktop why file:line</span> prints the answer, and{" "}
        <span className="t-code text-chalk/90">--open</span> opens the session. When it isn&rsquo;t sure, it says
        unknown.
      </>
    ),
    text: "Claude Code and Codex record every edit in their own session files. kennel reads those, replays the edits against the file as it is now, and names the session that wrote each line, with when and what you had asked. alt+shift+y opens that session with the question typed in; kennel-desktop why file:line prints the answer, and --open opens the session. When it isn't sure, it says unknown.",
  },
  {
    q: "Can kennel stop an agent before it uses up my Claude limit?",
    a: "Yes. Every tab shows its share of your 5-hour and weekly use, worked out from the token counts in its own session file. Set a brake on a tab, or one for while you're away, and kennel stops that tab at its share: it presses esc, then puts the tab to sleep if the agent goes on. Waking the tab resumes the same session.",
  },
  {
    q: "Is there a kennel app for Windows and macOS?",
    a: "Linux today. The Windows version is being tested on real PCs, and a test build is on the releases page. The macOS version is written and type-checked, and needs a tester with a Mac before it is called ready.",
  },
  {
    q: "Is kennel free?",
    a: "Yes. kennel is free and open source under the MIT license. There is no paid plan and no account.",
  },
  {
    q: "Do I need an account?",
    a: "No. There is no account, no telemetry and no server. kennel's own code opens no network connections. Your agents talk to their servers as they would in any terminal, and so does codex app-server when the usage popover asks it for your Codex limits.",
  },
  {
    q: "Which agents does it work with?",
    a: "Claude Code and Codex resume by their exact session id. kennel also knows 30 other agent CLIs, among them opencode, gemini, grok, agy, cursor, copilot, kimi, amp, droid, devin, aider and crush, and offers the ones you have installed. Waking their tabs continues their latest session in that folder, or starts a fresh one when the CLI can't do that safely. You can add any other CLI. Plain shell tabs work too.",
  },
  {
    q: "What happens when I close a tab?",
    a: (
      <>
        Nothing is deleted. Transcripts belong to Claude and Codex. <Keys keys="ctrl+shift+t" /> brings the tab back
        into the same session, and the last 20 wait under “recently closed”.
      </>
    ),
    text: "Nothing is deleted. Transcripts belong to Claude and Codex. ctrl+shift+t brings the tab back into the same session, and the last 20 wait under recently closed.",
  },
  {
    q: "Is it a real terminal?",
    a: "Yes. Each tab is a full terminal drawn on the GPU, with scrollback, find, links and color emoji. It is built with Rust and GPUI.",
  },
];

export function Faq() {
  return (
    <Section {...SECTIONS.faq} className="pb-[clamp(5rem,9vw,8.5rem)]">
      <Wrap className="grid grid-cols-1 gap-10 pt-[clamp(2.5rem,5vw,4.5rem)] lg:grid-cols-[1fr_1.5fr] lg:gap-12">
        <div className="lg:sticky lg:top-28 lg:self-start">
          <SectionHead title={["Fair questions."]} />
          <p className="t-small mt-5 text-smoke">
            Something else?{" "}
            <a
              className="rounded-(--radius-key) text-ash underline decoration-rule-hi underline-offset-4 transition-colors duration-(--dur-hover) hover:text-chalk hover:decoration-ash pointer-coarse:py-[13px]"
              href={`${REPO}/issues`}
            >
              Ask on GitHub
            </a>
            .
          </p>
        </div>
        <div className="border-b border-rule">
          {FAQ.map((f) => (
            <details key={f.q} className="group border-t border-rule">
              {/* The row lights a little under the pointer and a touch more
                  while pressed; it doesn't scale (a full-width row that
                  shrinks wobbles), the plus does. */}
              <summary className="group/q -mx-3 flex cursor-pointer list-none items-center gap-4 rounded-(--radius-control) px-3 py-5 text-[17px] leading-[1.4] font-medium tracking-[-0.006em] text-chalk transition-colors duration-(--dur-hover) select-none hover:bg-white/[0.025] active:bg-white/[0.04] [&::-webkit-details-marker]:hidden">
                <span className="text-pretty">{f.q}</span>
                {/* Tailwind's rotate-45 sets `rotate`, not `transform`, so
                    that is the property that transitions. Opening turns it
                    in 220ms, closing turns it back faster (160ms); reduced
                    motion lands the cross at once and keeps the color. */}
                <svg
                  viewBox="0 0 16 16"
                  className="ml-auto size-4 flex-none text-smoke [transition:rotate_220ms_var(--ease-ui),scale_120ms_var(--ease-ui),color_150ms_ease] group-open:rotate-45 group-hover:text-chalk group-active/q:scale-90 motion-reduce:[transition:color_150ms_ease] [details:not([open])_&]:[transition-duration:160ms,120ms,150ms]"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth={1.5}
                  strokeLinecap="round"
                  aria-hidden
                >
                  <path d="M8 3v10M3 8h10" />
                </svg>
              </summary>
              {/* The answer lifts 4px and fades in just after the row opens;
                  on close it fades out faster, with no wait. A closed answer
                  is skipped by content-visibility, so it has no style to
                  transition from: @starting-style gives it one. */}
              <p className="t-small max-w-[58ch] -translate-y-1 pr-8 pb-6 text-[15px] opacity-0 transition-[opacity,translate] duration-120 ease-(--ease-ui) group-open:translate-y-0 group-open:opacity-100 group-open:delay-75 group-open:duration-200 group-open:starting:-translate-y-1 group-open:starting:opacity-0 motion-reduce:translate-y-0 motion-reduce:group-open:starting:translate-y-0">
                {f.a}
              </p>
            </details>
          ))}
        </div>
      </Wrap>
    </Section>
  );
}
