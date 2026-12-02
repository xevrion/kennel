import { Band, BandHead } from "@/components/ui/band";
import { Dashes, Section } from "@/components/ui/frame";
import { REPO, SECTIONS } from "@/lib/sections";

// 10 Questions: a band, the heading beside the list. Each answer opens with the height animation from globals.css
// (::details-content) and fades in under it; the plus turns into a cross.
// The answers are plain words, so the page's FAQ structured data
// (app/structured-data.tsx) reads them as they are.
export const FAQ: { q: string; a: string }[] = [
    {
        q: "How does Kennel resume a Claude Code session after a restart?",
        a: "It saves each tab's session id the moment it changes, then resumes it with claude --resume or codex resume, in the folder it started in. When a Claude tab's transcript ends in the middle of a turn, Kennel says so at the next start and usually offers to continue it.",
    },
    {
        q: "Does Kennel change my Claude or Codex settings?",
        a: "No. It never writes to ~/.claude or ~/.codex, installs no hooks and never reads your login.",
    },
    {
        q: "What can undo bring back?",
        a: "Files in the tab's folder that Git's ignore rules don't exclude (read even in a folder that isn't a repository), up to 50 MB each; node_modules, .venv and __pycache__ are left out unless you change that. Not databases, and nothing outside the folder. Undo is off until you turn it on in Settings › Undo. While it is on, an agent tab's agent waits for the first copy of its folder, which takes seconds for a big folder, unless you press “Start Now”.",
    },
    {
        q: "How does Kennel know which agent wrote a line?",
        a: "It replays the edits Claude Code and Codex record in their own session files. When it isn't sure, it says unknown.",
    },
    {
        q: "Can I see who wrote a line from my editor?",
        a: "kennel-desktop lsp is a language server: hover a line to see the session that wrote it and what you had asked, or “unknown” when Kennel isn't sure, and open that session in Kennel from the code lens. It is tested by scripted sessions over pipes on a Mac, not yet in an editor. kennel-desktop why FILE:LINE --json gives the same answer to scripts.",
    },
    {
        q: "Can I see what my Claude and Codex sessions did in a project?",
        a: "kennel-desktop log lists it newest first, like git log: each thing you asked, the files its answer changed and every command it ran. --since and --file narrow it, and --json is for scripts. Tried only on a Mac so far.",
    },
    {
        q: "Can I show my tabs in a status bar or a shell prompt?",
        a: "kennel-desktop tabs lists every tab with its agent, state and folder, waiting lists the tabs waiting on you with what they ask, and events prints a line each time a tab changes. Add --json to any of them for scripts. They only read, and Kennel answers them only for your own user, on its local socket.",
    },
    {
        q: "How does the brake count my usage?",
        a: "From each session's own token counts. A Claude tab's sessions from before a /clear count after Kennel starts again; a Codex tab's from before Kennel last started aren't counted.",
    },
    {
        q: "Can the brake stop a tab before the window runs out?",
        a: "The brake is experimental: it is tested with stand-in agents that burn tokens on a schedule, not yet on a real Claude run. A tab's brake stops it at its share of the window: Esc first, then sleep. While an agent works, the forecast says when your 5-hour window runs out at the pace of the last 15 minutes, once the percentage has grown at least 3 points, if that is before it resets. The forecast only says so; it never stops a tab. Two settings, off unless you turn them on, do stop tabs: one keeps the end of the window for the tab you're in, and one stops a tab whose agent fails the same call the same way in 8 turns in a row with nothing else between, never one that sleeps between tries. Those two are tested on hand-written transcripts and the forecast only in unit tests, not yet on a running agent.",
    },
    {
        q: "Which agents does it work with?",
        a: "Claude Code and Codex resume by their exact session id. Kennel knows 30 other agent CLIs: Qwen Code, Pi, goose, Grok Build and GitHub Copilot CLI wake into a session id Kennel gives them, and most others continue their folder's latest session, as their docs say (checked against the docs, not run with each CLI). Any CLI you add and plain shells work too.",
    },
    {
        q: "Does Kennel run on Windows and macOS?",
        a: "Yes, it runs on Linux, macOS (Apple silicon; Intel in testing) and Windows. The same one-line install works on Linux and macOS, and Windows has its own in PowerShell. On Windows the basics have run on a real PC; notifications, undo, who wrote this and the brake there are in testing. Undo, who wrote a line and the brake's stop at a share have been used by hand on Linux only so far (the forecast, the reserve and the loop stop not by hand yet), and their automated tests also run on macOS; on macOS they're in testing too.",
    },
    {
        q: "Are the keys the same on macOS and Windows?",
        a: "No. This page shows the Linux keys. On a Mac they're ⌘ keys (⌘O opens a session, ⇧⌘U undoes), and on Windows Kennel stays off Alt (Ctrl+Shift+P, Ctrl+Shift+Backspace). “All Keys” in the app shows yours, and every key can be changed.",
    },
    {
        q: "Is it free? Do I need an account?",
        a: "Free and MIT licensed, with no account and no telemetry. Kennel's own code opens no network connections; the usage popover asks codex app-server, which talks to OpenAI.",
    },
];

export function Faq() {
    return (
        <Section {...SECTIONS.faq}>
            <Band
                side={
                    <BandHead
                        title={["Fair questions."]}
                        lede={
                            <>
                                Something else?{" "}
                                <a
                                    className="rounded-(--radius-key) text-ash underline decoration-rule-hi underline-offset-4 transition-colors duration-(--dur-hover) hover:text-chalk hover:decoration-ash pointer-coarse:py-[13px]"
                                    href={`${REPO}/issues`}
                                >
                                    Ask on GitHub
                                </a>
                                .
                            </>
                        }
                    />
                }
                art={
                    <div className="w-full self-start max-sm:px-3">
                        {FAQ.map((f, i) => (
                            // The rule sits outside the details, which shows nothing but
                            // its summary while closed.
                            <div key={f.q} className="relative">
                                {i > 0 && (
                                    <Dashes className="absolute inset-x-0 top-0" />
                                )}
                                <details className="group">
                                    {/* The row lights a little under the pointer and a touch more
                    while pressed; it doesn't scale (a full-width row that
                    shrinks wobbles), the plus does. */}
                                    <summary className="group/q -mx-3 flex cursor-pointer list-none items-center gap-4 rounded-(--radius-control) px-3 py-4 text-[16px] leading-[1.4] font-medium tracking-[-0.006em] text-chalk transition-colors duration-(--dur-hover) select-none hover:bg-foreground/[0.025] active:bg-foreground/[0.04] [&::-webkit-details-marker]:hidden">
                                        <span className="text-pretty">
                                            {f.q}
                                        </span>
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
                                    <p className="t-small max-w-[64ch] -translate-y-1 pr-8 pb-5 text-[15px] opacity-0 transition-[opacity,translate] duration-120 ease-(--ease-ui) group-open:translate-y-0 group-open:opacity-100 group-open:delay-75 group-open:duration-200 group-open:starting:-translate-y-1 group-open:starting:opacity-0 motion-reduce:translate-y-0 motion-reduce:group-open:starting:translate-y-0">
                                        {f.a}
                                    </p>
                                </details>
                            </div>
                        ))}
                    </div>
                }
            />
        </Section>
    );
}
