import {
  FolderTree,
  Gauge,
  GitBranch,
  ImageIcon,
  ListPlus,
  Palette,
  Plus,
  RotateCcw,
} from "lucide-react";
import { CopyCommand } from "@/components/copy-command";
import { HeroPanes } from "@/components/hero-panes";
import { PageKeys } from "@/components/page-keys";
import { InstallTabs } from "@/components/install-tabs";
import { Keys } from "@/components/marks";
import { NightDemo } from "@/components/night-demo";
import { PlugDemo } from "@/components/plug-demo";
import { SessionWall } from "@/components/session-wall";
import { ThemePicker } from "@/components/theme-picker";
import { ToastStack } from "@/components/toast-stack";
import { WindowDemo } from "@/components/window-demo";

const REPO = "https://github.com/xevrion/kennel";
const INSTALL = `git clone ${REPO} && kennel/desktop/packaging/install.sh`;

export default function Home() {
  return (
    <>
      <Nav />
      <main>
        <Hero />
        <Sessions />
        <Restart />
        <Sleep />
        <NeedsYou />
        <Different />
        <More />
        <Numbers />
        <Install />
        <Faq />
      </main>
      <Footer />
      <PageKeys />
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

const Wrap = ({ children, className = "" }: { children: React.ReactNode; className?: string }) => (
  <div className={`mx-auto w-full max-w-[1200px] px-5 sm:px-8 ${className}`}>{children}</div>
);

function Nav() {
  return (
    <header className="sticky top-0 z-40 border-b border-line bg-page/80 backdrop-blur-xl backdrop-saturate-150">
      <Wrap className="flex h-14 items-center gap-6">
        <a href="#top" className="flex items-center gap-2.5" aria-label="kennel, back to top">
          {/* eslint-disable-next-line @next/next/no-img-element */}
          <img src="/kennel.svg" alt="" className="size-6" />
          <span className="text-[15px] font-semibold tracking-[-0.01em]">kennel</span>
        </a>
        <nav className="hidden items-center gap-5 text-[13.5px] text-subtle md:flex">
          <a className="transition-colors duration-150 hover:text-fg" href="#sessions">Sessions</a>
          <a className="transition-colors duration-150 hover:text-fg" href="#restart">Restarts</a>
          <a className="transition-colors duration-150 hover:text-fg" href="#sleep">Sleep</a>
          <a className="transition-colors duration-150 hover:text-fg" href="#install">Install</a>
        </nav>
        <div className="ml-auto flex items-center gap-1.5">
          <ThemePicker />
          <a
            href={REPO}
            className="press flex h-8 items-center gap-2 rounded-lg bg-raised px-3 text-[13px] text-fg shadow-[0_0_0_1px_var(--color-line-strong)] hover:bg-raised-hover"
          >
            <GitHubMark className="size-4" />
            <span className="hidden sm:inline">Star on GitHub</span>
            <span className="sm:hidden">GitHub</span>
          </a>
        </div>
      </Wrap>
    </header>
  );
}

function Hero() {
  return (
    <section id="top" className="pt-16 pb-20 sm:pt-24">
      <Wrap className="relative">
        <div className="absolute -top-4 -right-2 hidden origin-top-right scale-[0.82] xl:block">
          <HeroPanes />
        </div>
        <p className="rise flex items-center gap-2.5 font-mono text-[12px] text-subtle" style={{ animationDelay: "0ms" }}>
          <span className="size-1.5 rounded-full bg-ok" aria-hidden />
          free and open source, for claude code and codex
        </p>
        <h1
          className="rise relative mt-6 text-[clamp(3rem,8.4vw,7.4rem)] leading-[0.9] font-semibold tracking-[-0.008em]"
          style={{ animationDelay: "70ms" }}
        >
          Your agents,
          <br />
          exactly where
          <br />
          you <span className="text-accent">left them.</span>
        </h1>
        <div className="mt-10 grid grid-cols-1 gap-8 lg:grid-cols-[1fr_auto] lg:items-end">
          <p
            className="rise max-w-[50ch] text-[clamp(1.05rem,1.5vw,1.2rem)] leading-relaxed text-muted"
            style={{ animationDelay: "150ms" }}
          >
            kennel keeps every Claude Code and Codex session in one native window. Close it, reboot
            or crash, and every tab comes back to its exact session. Nothing to import, nothing
            installed into your agents.
          </p>
          <div className="rise w-full max-w-[520px] lg:w-[460px]" style={{ animationDelay: "220ms" }}>
            <CopyCommand command={INSTALL} label="copy the install command" />
            <p className="mt-2.5 text-[12.5px] text-subtle">
              Linux today. macOS and Windows are in testing.{" "}
              <a className="text-muted underline decoration-line-strong underline-offset-4 hover:text-fg" href="#install">
                Other ways to install
              </a>
            </p>
          </div>
        </div>

        <div className="rise mt-16" style={{ animationDelay: "320ms", animationDuration: "1000ms" }}>
          <WindowDemo />
          <p className="mt-4 flex flex-wrap items-center gap-x-1.5 gap-y-1 text-[13px] text-subtle">
            A live copy of the app, not a video. Click a sleeping tab to wake it. This page knows
            kennel&rsquo;s keys too: try <Keys keys="alt+/" />
          </p>
        </div>
      </Wrap>
    </section>
  );
}

function Head({ eyebrow, title, children }: { eyebrow: React.ReactNode; title: React.ReactNode; children?: React.ReactNode }) {
  return (
    <div>
      <p className="font-mono text-[12px] text-accent">{eyebrow}</p>
      <h2 className="mt-4 text-[clamp(2.1rem,4.8vw,3.9rem)] leading-[0.98] font-semibold tracking-[-0.018em]">
        {title}
      </h2>
      {children && <div className="mt-6 max-w-[48ch] space-y-4 text-[16.5px] leading-relaxed text-muted">{children}</div>}
    </div>
  );
}

function Sessions() {
  return (
    <section id="sessions" className="scroll-mt-14 border-t border-line pt-24 pb-20">
      <Wrap className="grid grid-cols-1 gap-8 lg:grid-cols-2 lg:items-end">
        <Head eyebrow="alt+g" title={<>Every session<br />you ever ran.</>} />
        <p className="max-w-[46ch] text-[16.5px] leading-relaxed text-muted lg:justify-self-end">
          One key lists every Claude and Codex session on your disk, started in any terminal on any
          date. Search what you said and what the agent answered, and it opens in a tab, in the
          right folder, resumed by its exact id.
        </p>
      </Wrap>
      <div className="mt-14">
        <SessionWall />
      </div>
    </section>
  );
}

function Restart() {
  return (
    <section id="restart" className="scroll-mt-14 border-t border-line py-24">
      <Wrap className="grid grid-cols-1 items-center gap-14 lg:grid-cols-[1fr_1.15fr]">
        <Head eyebrow="close it, reboot, crash" title={<>Pull the plug.<br />Lose nothing.</>}>
          <p>
            kennel writes each tab&rsquo;s session id to disk the moment it changes, so even a{" "}
            <code className="font-mono text-[0.9em] text-fg">kill -9</code> loses nothing.
          </p>
          <p>
            When it opens again every tab is there, asleep, and the one you were on picks up its
            exact session with <code className="font-mono text-[0.9em] text-fg">claude --resume</code>.
          </p>
        </Head>
        <PlugDemo />
      </Wrap>
    </section>
  );
}

function Sleep() {
  return (
    <section id="sleep" className="scroll-mt-14 border-t border-line py-24">
      <Wrap className="grid grid-cols-1 items-center gap-14 lg:grid-cols-[1.1fr_1fr]">
        <div className="lg:order-2">
          <Head eyebrow="alt+shift+z" title={<>Sixteen tabs.<br />Three lights on.</>}>
            <p>
              Keep a tab for every project. One you aren&rsquo;t using can stop its process and give
              its memory back, then wake into the same session when you press enter.
            </p>
            <p>
              Idle tabs can go to sleep on their own after 15 minutes, an hour or four. kennel never
              puts one to sleep while its agent works, waits on you or runs a build.
            </p>
          </Head>
        </div>
        <div className="lg:order-1">
          <NightDemo />
        </div>
      </Wrap>
    </section>
  );
}

function NeedsYou() {
  return (
    <section id="needs" className="scroll-mt-14 border-t border-line py-24">
      <Wrap className="grid grid-cols-1 items-center gap-14 lg:grid-cols-[1fr_1fr]">
        <Head eyebrow="alt+u" title={<>Know which one<br />needs you.</>}>
          <p>
            Claude and Codex report when they start, finish or need an answer, and kennel shows it
            on every tab. No guessing from the screen, no hooks.
          </p>
          <p>
            <Keys keys="alt+u" /> jumps to the tab that has waited on you longest. A notification
            and the tray tell you when one needs you, and the inbox keeps what you missed.
          </p>
        </Head>
        <ToastStack />
      </Wrap>
    </section>
  );
}

const DIFFERENT = [
  ["It starts from the sessions you have", "Any Claude or Codex session on your disk opens in a tab. Nothing to import, nothing to start over."],
  ["It runs the real CLI, untouched", "No chat window of its own. A tab runs claude or codex exactly as it ships, so new features work the day they land."],
  ["It installs nothing into your agents", "No hooks, no plugins, no edits to ~/.claude or ~/.codex, and it never reads your login."],
  ["Tabs sleep", "A tab you aren't using uses no memory at all, and wakes into the same session."],
  ["Native and offline", "Rust, drawn on the GPU, no browser inside. About 160 MB with five tabs, and no network connections of its own."],
  ["Your work stays yours", "No task board and no agent of its own. kennel keeps your sessions in order; what the agents do is up to you."],
];

function Different() {
  return (
    <section className="border-t border-line py-24">
      <Wrap>
        <Head eyebrow="why kennel" title={<>Built around the sessions<br />you already have.</>} />
        <ol className="mt-16 grid grid-cols-1 gap-x-12 gap-y-12 sm:grid-cols-2 lg:grid-cols-3">
          {DIFFERENT.map(([title, text], i) => (
            <li key={title} className="border-t border-line pt-6">
              <span className="font-mono text-[13px] text-accent tabular-nums">0{i + 1}</span>
              <h3 className="mt-3 text-[18px] font-medium tracking-[-0.015em]">{title}</h3>
              <p className="mt-2 text-[14.5px] leading-relaxed text-subtle">{text}</p>
            </li>
          ))}
        </ol>
      </Wrap>
    </section>
  );
}

const MORE = [
  { icon: Gauge, title: "Plan limits in view", text: "Your Claude and Codex limits, and when they reset.", keys: "alt+l" },
  { icon: RotateCcw, title: "Keeps going overnight", text: "Hit a limit at 2am? kennel types “continue” the minute it resets." },
  { icon: ListPlus, title: "Queue the next message", text: "Type it while the agent works; it goes in when the turn ends.", keys: "alt+a" },
  { icon: GitBranch, title: "Branches and worktrees", text: "Every row shows its branch. Start a tab in a fresh worktree." },
  { icon: FolderTree, title: "Two accounts, side by side", text: "Folders carry their own environment: work in one, personal in another." },
  { icon: Plus, title: "Any agent CLI", text: "Presets for opencode, gemini, aider, cursor, copilot, qwen and more." },
  { icon: ImageIcon, title: "A terminal that knows code", text: "Click src/main.rs:42 to open your editor there. Hover an image to see it." },
  { icon: Palette, title: "31 themes", text: "The ones this page wears. Pick one up top.", keys: undefined },
];

function More() {
  return (
    <section className="border-t border-line py-24">
      <Wrap>
        <Head eyebrow="and the rest" title={<>The small things,<br />done for you.</>} />
        <div className="mt-14 grid grid-cols-1 gap-x-10 gap-y-10 sm:grid-cols-2 lg:grid-cols-4">
          {MORE.map(({ icon: Icon, title, text, keys }) => (
            <div key={title}>
              <div className="flex items-center gap-3">
                <Icon className="size-[18px] text-muted" strokeWidth={1.5} aria-hidden />
                {keys && <Keys keys={keys} />}
              </div>
              <h3 className="mt-3.5 text-[15px] font-medium">{title}</h3>
              <p className="mt-1.5 text-[14px] leading-relaxed text-subtle">{text}</p>
            </div>
          ))}
        </div>
      </Wrap>
    </section>
  );
}

const NUMBERS = [
  { value: "160", unit: "MB", label: "for kennel and five tabs" },
  { value: "1", unit: "s", label: "to the first window" },
  { value: "0", unit: "", label: "network connections of its own" },
  { value: "0", unit: "", label: "hooks in your agents" },
];

function Numbers() {
  return (
    <section className="border-t border-line">
      <Wrap className="grid grid-cols-2 lg:grid-cols-4">
        {NUMBERS.map((n, i) => (
          <div
            key={n.label}
            className={`py-14 ${i % 2 ? "pl-6 sm:pl-10" : ""} ${i > 0 ? "lg:border-l lg:border-line lg:pl-10" : ""} ${i % 2 ? "border-l border-line" : ""} ${i > 1 ? "border-t border-line lg:border-t-0" : ""}`}
          >
            <p className="font-mono text-[clamp(2.6rem,6vw,4.5rem)] leading-none font-medium tracking-[-0.03em] tabular-nums">
              {n.value}
              <span className="ml-1 text-[0.45em] tracking-[-0.02em] text-subtle">{n.unit}</span>
            </p>
            <p className="mt-3 text-[13px] text-subtle">{n.label}</p>
          </div>
        ))}
      </Wrap>
      <Wrap>
        <p className="border-t border-line py-5 text-[12px] text-subtle">
          Measured on one laptop with five shell tabs.{" "}
          <a className="underline decoration-line-strong underline-offset-4 hover:text-muted" href={`${REPO}/blob/main/desktop/README.md#numbers`}>
            How, and how to check it yourself
          </a>
          .
        </p>
      </Wrap>
    </section>
  );
}

function Install() {
  return (
    <section id="install" className="scroll-mt-14 border-t border-line py-28">
      <Wrap>
        <div className="mx-auto max-w-[760px] text-center">
          <h2 className="text-[clamp(2.4rem,6vw,4.75rem)] leading-[0.95] font-semibold tracking-[-0.02em]">
            Bring your agents <span className="text-accent">home.</span>
          </h2>
          <p className="mt-5 text-[16.5px] text-muted">
            Free and MIT licensed. You need claude or codex on your PATH for agent tabs.
          </p>
        </div>
        <div className="mt-12">
          <InstallTabs />
        </div>
      </Wrap>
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
    a: "Yes. Each tab is a full terminal drawn on the GPU, with scrollback, find, links and color emoji. It is built with Rust and GPUI, the framework Zed is built on.",
  },
];

function Faq() {
  return (
    <section className="border-t border-line py-24">
      <Wrap className="grid grid-cols-1 gap-12 lg:grid-cols-[1fr_1.5fr]">
        <Head eyebrow="questions" title="Fair questions." />
        <div className="divide-y divide-line border-y border-line">
          {FAQ.map((f) => (
            <details key={f.q} className="group">
              <summary className="flex cursor-pointer list-none items-center gap-4 py-5 text-[16px] text-fg [&::-webkit-details-marker]:hidden">
                {f.q}
                <Plus
                  className="ml-auto size-4 flex-none text-subtle transition-transform duration-200 ease-(--ease-out) group-open:rotate-45"
                  strokeWidth={1.75}
                  aria-hidden
                />
              </summary>
              <p className="-mt-1 pr-8 pb-5 text-[15px] leading-relaxed text-subtle">{f.a}</p>
            </details>
          ))}
        </div>
      </Wrap>
    </section>
  );
}

function Footer() {
  return (
    <footer className="overflow-hidden border-t border-line">
      <Wrap className="flex flex-col gap-6 pt-12 sm:flex-row sm:items-start">
        <p className="max-w-[44ch] text-[13px] leading-relaxed text-subtle">
          kennel is an independent project, not affiliated with Anthropic or OpenAI. Claude Code and
          Codex are their trademarks.
        </p>
        <nav className="flex flex-wrap gap-x-5 gap-y-2 text-[13px] text-subtle sm:ml-auto">
          <a className="hover:text-fg" href={REPO}>GitHub</a>
          <a className="hover:text-fg" href={`${REPO}/blob/main/desktop/README.md`}>Guide</a>
          <a className="hover:text-fg" href={`${REPO}/blob/main/CHANGELOG.md`}>Changelog</a>
          <a className="hover:text-fg" href={`${REPO}/blob/main/PRIVACY.md`}>Privacy</a>
          <a className="hover:text-fg" href={`${REPO}/blob/main/LICENSE`}>MIT license</a>
        </nav>
      </Wrap>
      <p
        className="mt-8 -mb-[0.22em] text-center text-[clamp(6rem,27vw,24rem)] leading-[0.8] font-semibold tracking-[-0.055em] text-raised font-display select-none"
        aria-hidden
      >
        kennel
      </p>
    </footer>
  );
}
