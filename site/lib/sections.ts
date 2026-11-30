// The page's sections, in order. Each section component passes its entry to
// <Section {...SECTIONS.x}>, the nav shows the active one as a path, and the
// numbers stay in order when sections move. Change the order here and in
// app/page.tsx together.

export const SECTIONS = {
  agents: { id: "agents", index: "01", name: "any agent cli" },
  sessions: { id: "sessions", index: "02", name: "sessions", keys: "alt+g" },
  restart: { id: "restart", index: "03", name: "restarts" },
  sleep: { id: "sleep", index: "04", name: "sleep", keys: "alt+shift+z" },
  needs: { id: "needs", index: "05", name: "needs you", keys: "alt+u" },
  did: { id: "take-it-back", index: "06", name: "take it back" },
  side: { id: "side-by-side", index: "07", name: "side by side" },
  details: { id: "details", index: "08", name: "small things" },
  numbers: { id: "numbers", index: "09", name: "numbers" },
  install: { id: "install", index: "10", name: "install" },
  faq: { id: "faq", index: "11", name: "questions" },
  get: { id: "get-kennel", index: "12", name: "get kennel" },
} as const;

export type SectionId = keyof typeof SECTIONS;

export const REPO = "https://github.com/xevrion/kennel";
export const INSTALL = "curl -fsSL https://getkennel.dev/install.sh | sh";
export const INSTALL_WINDOWS = "irm https://getkennel.dev/install.ps1 | iex";
