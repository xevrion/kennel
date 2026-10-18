import {
  BellRing,
  FolderTree,
  GitBranch,
  Gauge,
  History,
  ImageIcon,
  ListPlus,
  Moon,
  Palette,
  Plus,
  RotateCcw,
  SquareTerminal,
  Unplug,
  UserRound,
  WifiOff,
} from "lucide-react";
import { InstallTabs } from "@/components/install-tabs";
import { Keys, StatusMark } from "@/components/marks";
import { PickerDemo } from "@/components/picker-demo";
import { SleepDemo } from "@/components/sleep-demo";
import { WindowDemo } from "@/components/window-demo";

const REPO = "https://github.com/xevrion/kennel";

export default function Home() {
  return (
    <>
      <Nav />
      <main>
        <Hero />
        <Different />
        <Features />
        <More />
        <Numbers />
        <Install />
        <Faq />
      </main>
      <Footer />
    </>
  );
}

function GitHubMark({ className = "" }: { className?: string }) {
  return (
    <svg viewBox="0 0 16 16" className={className} fill="currentColor" aria-hidden>
      <path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0016 8c0-4.42-3.58-8-8-8z" />
    </svg>
  );
}

function Nav() {
  return (
    <header className="sticky top-0 z-40 border-b border-line bg-page/75 backdrop-blur-xl backdrop-saturate-150">
      <div className="mx-auto flex h-14 max-w-[1120px] items-center gap-6 px-5">
        <a href="#top" className="flex items-center gap-2.5" aria-label="kennel, back to top">
          {/* eslint-disable-next-line @next/next/no-img-element */}
          <img src="/kennel.svg" alt="" className="size-6" />
          <span className="text-[15px] font-semibold tracking-[-0.01em]">kennel</span>
        </a>
        <nav className="hidden items-center gap-5 text-[13.5px] text-subtle sm:flex">
          <a className="transition-colors duration-150 hover:text-fg" href="#features">Features</a>
          <a className="transition-colors duration-150 hover:text-fg" href="#install">Install</a>
          <a className="transition-colors duration-150 hover:text-fg" href="#faq">FAQ</a>
        </nav>
        <a
          href={REPO}
          className="press ml-auto flex h-8 items-center gap-2 rounded-lg bg-raised px-3 text-[13px] text-fg shadow-[0_0_0_1px_var(--color-line-strong)] transition-colors duration-150 hover:bg-[#2a2a3d]"
        >
          <GitHubMark className="size-4" />
          Star on GitHub
        </a>
      </div>
    </header>
  );
}

function Hero() {
  return (
    <section id="top" className="mx-auto max-w-[1120px] px-5 pt-16 pb-24 sm:pt-20">
      <div className="mx-auto flex max-w-[760px] flex-col items-center text-center">
        <p
          className="rise inline-flex items-center gap-2 rounded-full bg-mantle px-3 py-1 text-[12.5px] text-muted shadow-[0_0_0_1px_var(--color-line)]"
          style={{ animationDelay: "0ms" }}
        >
          <span className="size-1.5 rounded-full bg-ok" aria-hidden />
          Free and open source, for Claude Code and Codex
        </p>
        <h1
          className="rise mt-6 text-[clamp(2.6rem,7vw,4.75rem)] leading-[1.02] font-semibold tracking-[-0.04em]"
          style={{ animationDelay: "80ms" }}
        >
          Your agents, exactly where you left them.
        </h1>
        <p
          className="rise mt-6 max-w-[56ch] text-[clamp(1rem,1.6vw,1.125rem)] leading-relaxed text-muted"
          style={{ animationDelay: "160ms" }}
        >
          kennel keeps every coding agent you run in one native window. Close it, reboot or crash,
          and every tab comes back to its exact session.
        </p>
        <div className="rise mt-9 flex flex-wrap justify-center gap-3" style={{ animationDelay: "240ms" }}>
          <a
            href="#install"
            className="press flex h-11 items-center rounded-xl bg-fg px-5 text-[14.5px] font-medium text-page transition-colors duration-150 hover:bg-white"
          >
            Install for Linux
          </a>
          <a
            href={REPO}
            className="press flex h-11 items-center gap-2 rounded-xl bg-raised px-5 text-[14.5px] text-fg shadow-[0_0_0_1px_var(--color-line-strong)] transition-colors duration-150 hover:bg-[#2a2a3d]"
          >
            <GitHubMark className="size-4" />
            View the code
          </a>
        </div>
        <p className="rise mt-4 text-[12.5px] text-subtle" style={{ animationDelay: "300ms" }}>
          Linux today. macOS and Windows are in testing.
        </p>
      </div>

      <div className="rise mx-auto mt-14 max-w-[1000px]" style={{ animationDelay: "380ms", animationDuration: "900ms" }}>
        <WindowDemo />
        <p className="mt-5 text-center text-[13px] text-subtle">
          This is a live copy of the app. Click a sleeping tab to wake it, or close kennel and watch
          every tab come back.
        </p>
      </div>
    </section>
  );
}

function SectionHead({ eyebrow, title, children }: { eyebrow: string; title: string; children?: React.ReactNode }) {
  return (
    <div className="max-w-[640px]">
      <p className="font-mono text-[12px] tracking-[0.02em] text-accent">{eyebrow}</p>
      <h2 className="mt-3 text-[clamp(1.75rem,3.6vw,2.5rem)] leading-[1.1] font-semibold tracking-[-0.03em]">
        {title}
      </h2>
      {children && <p className="mt-4 text-[16px] leading-relaxed text-muted">{children}</p>}
    </div>
  );
}

const DIFFERENT = [
  {
    icon: History,
    title: "It starts from the sessions you have",
    text: "Any Claude or Codex session on your disk, started in any terminal on any date, opens in a tab. Nothing to import.",
  },
  {
    icon: SquareTerminal,
    title: "It runs the real CLI, untouched",
    text: "No chat window of its own. A tab runs claude or codex exactly as it ships, so new features work the day they come out.",
  },
  {
    icon: Unplug,
    title: "It installs nothing into your agents",
    text: "No hooks, no plugins, no edits to ~/.claude or ~/.codex. It never reads your login.",
  },
  {
    icon: Moon,
    title: "Tabs sleep",
    text: "A tab you aren't using stops its process and uses no memory, then wakes into the same session when you press enter.",
  },
  {
    icon: WifiOff,
    title: "Native, light and offline",
    text: "Built in Rust and drawn on the GPU, with no browser inside. About 160 MB for kennel and five tabs, and no network connections of its own.",
  },
  {
    icon: UserRound,
    title: "Your work stays yours",
    text: "No task board and no agent of its own. kennel keeps your sessions in order and tells you which one needs you.",
  },
];

function Different() {
  return (
    <section className="border-t border-line">
      <div className="mx-auto max-w-[1120px] px-5 py-24">
        <SectionHead eyebrow="why kennel" title="Built around the sessions you already have.">
          Most agent tools want you to start over inside them. kennel picks up the sessions on your
          disk, and keeps them safe from then on.
        </SectionHead>
        <div className="mt-14 grid gap-px overflow-hidden rounded-2xl bg-line sm:grid-cols-2 lg:grid-cols-3">
          {DIFFERENT.map(({ icon: Icon, title, text }) => (
            <div key={title} className="bg-page p-6">
              <Icon className="size-5 text-accent" strokeWidth={1.5} aria-hidden />
              <h3 className="mt-4 text-[15.5px] font-medium tracking-[-0.01em]">{title}</h3>
              <p className="mt-2 text-[14px] leading-relaxed text-subtle">{text}</p>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}

function Feature({
  eyebrow,
  title,
  children,
  demo,
  flip = false,
}: {
  eyebrow: string;
  title: string;
  children: React.ReactNode;
  demo: React.ReactNode;
  flip?: boolean;
}) {
  return (
    <div className="grid items-center gap-10 lg:grid-cols-[1fr_1.1fr] lg:gap-16">
      <div className={`min-w-0 ${flip ? "lg:order-2" : ""}`}>
        <SectionHead eyebrow={eyebrow} title={title} />
        <div className="mt-5 space-y-4 text-[15.5px] leading-relaxed text-muted">{children}</div>
      </div>
      <div className={`min-w-0 ${flip ? "lg:order-1" : ""}`}>{demo}</div>
    </div>
  );
}

const STATES = [
  { status: "working" as const, label: "working", text: "the agent is busy" },
  { status: "waiting" as const, label: "waiting on you", text: "it asked something, or needs a yes" },
  { status: "running" as const, label: "running", text: "awake and idle at its prompt" },
  { status: "asleep" as const, label: "asleep", text: "no process, no memory, one key from back" },
];

function Features() {
  return (
    <section id="features" className="scroll-mt-14 border-t border-line">
      <div className="mx-auto max-w-[1120px] space-y-28 px-5 py-24">
        <Feature
          eyebrow="alt+g"
          title="Every session you ever ran."
          demo={<PickerDemo />}
        >
          <p>
            One key lists every Claude and Codex session on your disk, from any terminal and any
            date. Pick one and it opens in a tab, in the right folder, resumed by its exact id.
          </p>
          <p>
            Forgot the name? Search inside them: what you said and what the agent answered. The
            first search takes a few seconds, every one after takes milliseconds.
          </p>
        </Feature>

        <Feature
          flip
          eyebrow="alt+u"
          title="Know which agent needs you."
          demo={
            <div className="rounded-[14px] bg-base p-2 shadow-[0_0_0_1px_rgb(205_214_244/0.1),0_16px_48px_-20px_rgb(0_0_0/0.7)]">
              <ul>
                {STATES.map((s) => (
                  <li key={s.label} className="flex items-center gap-3 rounded-lg px-3 py-3">
                    <StatusMark status={s.status} />
                    <span className="w-[120px] flex-none text-[13.5px] text-fg">{s.label}</span>
                    <span className="min-w-0 truncate text-[13px] text-subtle">{s.text}</span>
                  </li>
                ))}
              </ul>
              <div className="mt-1 flex items-start gap-3 rounded-[10px] bg-mantle p-3.5">
                <BellRing className="mt-0.5 size-4 flex-none text-warn" strokeWidth={1.75} aria-hidden />
                <div className="min-w-0">
                  <p className="text-[13.5px] text-fg">hero copy is waiting on you</p>
                  <p className="mt-0.5 truncate text-[12.5px] text-subtle">
                    “Which one should I use?” · ~/Coding/site
                  </p>
                </div>
                <span className="ml-auto flex-none text-[12px] text-subtle">now</span>
              </div>
            </div>
          }
        >
          <p>
            Every tab shows what its agent is doing. Claude and Codex report it themselves, so
            kennel never guesses from the screen.
          </p>
          <p>
            <Keys keys="alt+u" /> jumps to the tab that has waited on you longest. A notification
            and the tray tell you when one finishes in the background, and the inbox lists
            everything you missed.
          </p>
        </Feature>

        <Feature eyebrow="alt+shift+z" title="Fifteen tabs. Only the busy ones cost memory." demo={<SleepDemo />}>
          <p>
            Keep a tab for every project and every task. Idle tabs can go to sleep on their own
            after 15 minutes, an hour or four, and they wake into the same session when you press
            enter.
          </p>
          <p>
            kennel never puts a tab to sleep while its agent works, waits on you or runs a build.
          </p>
        </Feature>
      </div>
    </section>
  );
}

const MORE = [
  { icon: Gauge, title: "Plan limits in view", text: "alt+l shows your Claude and Codex limits and when they reset." },
  { icon: RotateCcw, title: "Keeps going overnight", text: "Hit your limit? kennel types “continue” the minute it resets." },
  { icon: ListPlus, title: "Queue the next message", text: "alt+a while an agent works; it goes in when the turn ends." },
  { icon: GitBranch, title: "Branches and worktrees", text: "Every row shows its branch. Start a tab in a fresh worktree." },
  { icon: FolderTree, title: "Two accounts, side by side", text: "Folders carry their own environment: work in one, personal in another." },
  { icon: Plus, title: "Any agent CLI", text: "Presets for opencode, gemini, aider, cursor, copilot, qwen and more." },
  { icon: ImageIcon, title: "A terminal that knows code", text: "Click src/main.rs:42 to open your editor there. Hover an image to see it." },
  { icon: Palette, title: "31 themes", text: "With a live gallery, color emoji and every key yours to change." },
];

function More() {
  return (
    <section className="border-t border-line">
      <div className="mx-auto max-w-[1120px] px-5 py-24">
        <SectionHead eyebrow="and the rest" title="The small things you do all day, done for you." />
        <div className="mt-12 grid gap-x-10 gap-y-9 sm:grid-cols-2 lg:grid-cols-4">
          {MORE.map(({ icon: Icon, title, text }) => (
            <div key={title}>
              <Icon className="size-[18px] text-muted" strokeWidth={1.5} aria-hidden />
              <h3 className="mt-3 text-[14.5px] font-medium">{title}</h3>
              <p className="mt-1.5 text-[13.5px] leading-relaxed text-subtle">{text}</p>
            </div>
          ))}
        </div>
      </div>
    </section>
  );
}

const NUMBERS = [
  { value: "160 MB", label: "for kennel and five tabs" },
  { value: "1s", label: "to the first window" },
  { value: "0", label: "network connections of its own" },
  { value: "31", label: "themes built in" },
];

function Numbers() {
  return (
    <section className="border-t border-line">
      <div className="mx-auto grid max-w-[1120px] grid-cols-2 gap-y-10 px-5 py-16 lg:grid-cols-4">
        {NUMBERS.map((n) => (
          <div key={n.label} className="text-center">
            <p className="font-mono text-[clamp(1.75rem,4vw,2.5rem)] font-medium tracking-[-0.03em] tabular-nums">
              {n.value}
            </p>
            <p className="mt-1 text-[13px] text-subtle">{n.label}</p>
          </div>
        ))}
      </div>
      <p className="pb-14 text-center text-[12px] text-subtle">
        Measured on one laptop with five shell tabs.{" "}
        <a className="underline decoration-line-strong underline-offset-4 hover:text-muted" href={`${REPO}/blob/main/desktop/README.md#numbers`}>
          How, and how to check it yourself
        </a>
        .
      </p>
    </section>
  );
}

function Install() {
  return (
    <section id="install" className="scroll-mt-14 border-t border-line">
      <div className="mx-auto max-w-[1120px] px-5 py-24">
        <div className="mx-auto max-w-[640px] text-center">
          <h2 className="text-[clamp(1.75rem,3.6vw,2.5rem)] leading-[1.1] font-semibold tracking-[-0.03em]">
            Bring your agents home.
          </h2>
          <p className="mt-4 text-[16px] text-muted">
            Free and MIT licensed. You need claude or codex on your PATH for agent tabs.
          </p>
        </div>
        <div className="mt-10">
          <InstallTabs />
        </div>
      </div>
    </section>
  );
}

const FAQ = [
  {
    q: "Does kennel change my Claude or Codex settings?",
    a: "No. kennel never writes to ~/.claude or ~/.codex, installs no hooks and never reads your login. Working and waiting come from what the CLIs already print.",
  },
  {
    q: "Do I need an account?",
    a: "No. There is no account, no telemetry and no server. kennel's own code opens no network connections. Your agents talk to their servers as they would in any terminal.",
  },
  {
    q: "Which agents does it work with?",
    a: "Claude Code and Codex resume by their exact session id. There are presets for opencode, gemini, aider, cursor, copilot, qwen, pi and crush, and you can add any other CLI. Plain shell tabs work too.",
  },
  {
    q: "What happens when I close a tab?",
    a: "Nothing is deleted. Transcripts belong to Claude and Codex. ctrl+shift+t brings the tab back into the same session, and the last 20 wait under “recently closed”.",
  },
  {
    q: "Is it a real terminal?",
    a: "Yes. Each tab is a full terminal, drawn on the GPU, with scrollback, find, links and color emoji. It is built with Rust and GPUI, the framework Zed is built on.",
  },
];

function Faq() {
  return (
    <section id="faq" className="scroll-mt-14 border-t border-line">
      <div className="mx-auto grid max-w-[1120px] gap-12 px-5 py-24 lg:grid-cols-[1fr_1.6fr]">
        <SectionHead eyebrow="questions" title="Fair questions." />
        <div className="divide-y divide-line border-y border-line">
          {FAQ.map((f) => (
            <details key={f.q} className="group">
              <summary className="flex cursor-pointer list-none items-center gap-4 py-5 text-[15.5px] text-fg [&::-webkit-details-marker]:hidden">
                {f.q}
                <Plus
                  className="ml-auto size-4 flex-none text-subtle transition-transform duration-200 ease-(--ease-out) group-open:rotate-45"
                  strokeWidth={1.75}
                  aria-hidden
                />
              </summary>
              <p className="-mt-1 pb-5 pr-8 text-[14.5px] leading-relaxed text-subtle">{f.a}</p>
            </details>
          ))}
        </div>
      </div>
    </section>
  );
}

function Footer() {
  return (
    <footer className="border-t border-line">
      <div className="mx-auto flex max-w-[1120px] flex-col gap-6 px-5 py-10 sm:flex-row sm:items-center">
        <div className="flex items-center gap-2.5">
          {/* eslint-disable-next-line @next/next/no-img-element */}
          <img src="/kennel.svg" alt="" className="size-5" />
          <span className="text-[14px] font-medium">kennel</span>
        </div>
        <nav className="flex flex-wrap gap-x-5 gap-y-2 text-[13px] text-subtle sm:ml-auto">
          <a className="hover:text-fg" href={REPO}>GitHub</a>
          <a className="hover:text-fg" href={`${REPO}/blob/main/desktop/README.md`}>Guide</a>
          <a className="hover:text-fg" href={`${REPO}/blob/main/CHANGELOG.md`}>Changelog</a>
          <a className="hover:text-fg" href={`${REPO}/blob/main/PRIVACY.md`}>Privacy</a>
          <a className="hover:text-fg" href={`${REPO}/blob/main/LICENSE`}>MIT license</a>
        </nav>
      </div>
      <p className="mx-auto max-w-[1120px] px-5 pb-10 text-[12px] leading-relaxed text-subtle/80">
        kennel is an independent project, not affiliated with Anthropic or OpenAI. Claude Code and
        Codex are their trademarks.
      </p>
    </footer>
  );
}
