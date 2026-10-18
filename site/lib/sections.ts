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
  why: { id: "why", index: "06", name: "why kennel" },
  details: { id: "details", index: "07", name: "small things" },
  numbers: { id: "numbers", index: "08", name: "numbers" },
  install: { id: "install", index: "09", name: "install" },
  faq: { id: "faq", index: "10", name: "questions" },
} as const;

export type SectionId = keyof typeof SECTIONS;

export const REPO = "https://github.com/xevrion/kennel";
export const INSTALL = `git clone ${REPO} && kennel/desktop/packaging/install.sh`;
