// Every theme kennel ships, copied from desktop/src/ui/palettes.rs (each
// upstream theme is MIT; see the credits there). Regenerate when that changes.

export type Theme = {
  // The status color of a working tab, when it isn't the accent.
  working?: string;
  id: string;
  name: string;
  dark: boolean;
  bg: string;
  bgAlt: string;
  fg: string;
  muted: string;
  accent: string;
  ok: string;
  warn: string;
  danger: string;
  blue: string;
};

// The site's own colors, from kennel's icon. Not one of the app's themes.
export const BRAND: Theme = {id: "kennel", name: "kennel", dark: true, bg: "#16161a", bgAlt: "#121215", fg: "#ececef", muted: "#a9a9b3", accent: "#ffa21a", working: "#f4f4f6", ok: "#74d99f", warn: "#ffc94a", danger: "#ff6b5b", blue: "#8ab4ff"};

export const THEMES: Theme[] = [
  BRAND,
  {id: "kennel-dark", name: "kennel dark", dark: true, bg: "#1e1e2e", bgAlt: "#181825", fg: "#cdd6f4", muted: "#a6adc8", accent: "#cba6f7", ok: "#a6e3a1", warn: "#f9e2af", danger: "#f38ba8", blue: "#89b4fa"},
  {id: "catppuccin-mocha", name: "catppuccin mocha", dark: true, bg: "#1e1e2e", bgAlt: "#181825", fg: "#cdd6f4", muted: "#a6adc8", accent: "#cba6f7", ok: "#a6e3a1", warn: "#f9e2af", danger: "#f38ba8", blue: "#89b4fa"},
  {id: "catppuccin-macchiato", name: "catppuccin macchiato", dark: true, bg: "#24273a", bgAlt: "#1e2030", fg: "#cad3f5", muted: "#a5adcb", accent: "#c6a0f6", ok: "#a6da95", warn: "#eed49f", danger: "#ed8796", blue: "#8aadf4"},
  {id: "catppuccin-frappe", name: "catppuccin frapp\u00e9", dark: true, bg: "#303446", bgAlt: "#292c3c", fg: "#c6d0f5", muted: "#a5adce", accent: "#ca9ee6", ok: "#a6d189", warn: "#e5c890", danger: "#e78284", blue: "#8caaee"},
  {id: "tokyo-night", name: "tokyo night", dark: true, bg: "#1a1b26", bgAlt: "#16161e", fg: "#c0caf5", muted: "#a9b1d6", accent: "#7aa2f7", ok: "#9ece6a", warn: "#e0af68", danger: "#f7768e", blue: "#7aa2f7"},
  {id: "tokyo-night-storm", name: "tokyo night storm", dark: true, bg: "#24283b", bgAlt: "#1f2335", fg: "#c0caf5", muted: "#a9b1d6", accent: "#7aa2f7", ok: "#9ece6a", warn: "#e0af68", danger: "#f7768e", blue: "#7aa2f7"},
  {id: "rose-pine", name: "ros\u00e9 pine", dark: true, bg: "#191724", bgAlt: "#1f1d2e", fg: "#e0def4", muted: "#908caa", accent: "#c4a7e7", ok: "#9ccfd8", warn: "#f6c177", danger: "#eb6f92", blue: "#9ccfd8"},
  {id: "rose-pine-moon", name: "ros\u00e9 pine moon", dark: true, bg: "#232136", bgAlt: "#2a273f", fg: "#e0def4", muted: "#908caa", accent: "#c4a7e7", ok: "#9ccfd8", warn: "#f6c177", danger: "#eb6f92", blue: "#9ccfd8"},
  {id: "gruvbox-dark", name: "gruvbox dark", dark: true, bg: "#282828", bgAlt: "#1d2021", fg: "#ebdbb2", muted: "#a89984", accent: "#fe8019", ok: "#b8bb26", warn: "#fabd2f", danger: "#fb4934", blue: "#458588"},
  {id: "everforest-dark", name: "everforest dark", dark: true, bg: "#2d353b", bgAlt: "#232a2e", fg: "#d3c6aa", muted: "#9da9a0", accent: "#a7c080", ok: "#83c092", warn: "#dbbc7f", danger: "#e67e80", blue: "#7fbbb3"},
  {id: "kanagawa-wave", name: "kanagawa wave", dark: true, bg: "#1f1f28", bgAlt: "#16161d", fg: "#dcd7ba", muted: "#c8c093", accent: "#7e9cd8", ok: "#98bb6c", warn: "#ff9e3b", danger: "#e82424", blue: "#7e9cd8"},
  {id: "nord", name: "nord", dark: true, bg: "#2e3440", bgAlt: "#3b4252", fg: "#d8dee9", muted: "#a5abb6", accent: "#88c0d0", ok: "#a3be8c", warn: "#ebcb8b", danger: "#bf616a", blue: "#81a1c1"},
  {id: "dracula", name: "dracula", dark: true, bg: "#282a36", bgAlt: "#21222c", fg: "#f8f8f2", muted: "#a8acc4", accent: "#bd93f9", ok: "#50fa7b", warn: "#ffb86c", danger: "#ff5555", blue: "#bd93f9"},
  {id: "one-dark", name: "one dark", dark: true, bg: "#282c33", bgAlt: "#2f343e", fg: "#dce0e5", muted: "#a9afbc", accent: "#74ade8", ok: "#a1c181", warn: "#dec184", danger: "#d07277", blue: "#61afef"},
  {id: "github-dark", name: "github dark", dark: true, bg: "#0d1117", bgAlt: "#010409", fg: "#f0f6fc", muted: "#9198a1", accent: "#4493f8", ok: "#3fb950", warn: "#d29922", danger: "#f85149", blue: "#58a6ff"},
  {id: "github-dark-dimmed", name: "github dark dimmed", dark: true, bg: "#212830", bgAlt: "#151b23", fg: "#d1d7e0", muted: "#9198a1", accent: "#478be6", ok: "#57ab5a", warn: "#c69026", danger: "#e5534b", blue: "#539bf5"},
  {id: "ayu-dark", name: "ayu dark", dark: true, bg: "#0d1016", bgAlt: "#1f2127", fg: "#bfbdb6", muted: "#8a8986", accent: "#5ac1fe", ok: "#aad84c", warn: "#feb454", danger: "#ef7177", blue: "#5ac1fe"},
  {id: "ayu-mirage", name: "ayu mirage", dark: true, bg: "#242835", bgAlt: "#353944", fg: "#cccac2", muted: "#9a9a98", accent: "#72cffe", ok: "#d5fe80", warn: "#fecf72", danger: "#f18779", blue: "#72cffe"},
  {id: "solarized-dark", name: "solarized dark", dark: true, bg: "#002b36", bgAlt: "#073642", fg: "#93a1a1", muted: "#839496", accent: "#268bd2", ok: "#859900", warn: "#b58900", danger: "#dc322f", blue: "#268bd2"},
  {id: "night-owl", name: "night owl", dark: true, bg: "#011627", bgAlt: "#01111d", fg: "#d6deeb", muted: "#89a4bb", accent: "#7e57c2", ok: "#22da6e", warn: "#ffca28", danger: "#ef5350", blue: "#82aaff"},
  {id: "kennel-light", name: "kennel light", dark: false, bg: "#eff1f5", bgAlt: "#e6e9ef", fg: "#2b2d42", muted: "#4c4f69", accent: "#7c2fd6", ok: "#2f8a1e", warn: "#9a6010", danger: "#c4123a", blue: "#1e66f5"},
  {id: "catppuccin-latte", name: "catppuccin latte", dark: false, bg: "#eff1f5", bgAlt: "#e6e9ef", fg: "#4c4f69", muted: "#696c83", accent: "#8839ef", ok: "#40a02b", warn: "#df8e1d", danger: "#d20f39", blue: "#1e66f5"},
  {id: "tokyo-night-day", name: "tokyo night day", dark: false, bg: "#e1e2e7", bgAlt: "#d0d5e3", fg: "#3760bf", muted: "#3860bf", accent: "#2e7de9", ok: "#587539", warn: "#8c6c3e", danger: "#f52a65", blue: "#2e7de9"},
  {id: "rose-pine-dawn", name: "ros\u00e9 pine dawn", dark: false, bg: "#faf4ed", bgAlt: "#f2e9e1", fg: "#464261", muted: "#716d8b", accent: "#907aa9", ok: "#56949f", warn: "#ea9d34", danger: "#b4637a", blue: "#56949f"},
  {id: "gruvbox-light", name: "gruvbox light", dark: false, bg: "#fbf1c7", bgAlt: "#f2e5bc", fg: "#3c3836", muted: "#776b60", accent: "#af3a03", ok: "#79740e", warn: "#b57614", danger: "#9d0006", blue: "#458588"},
  {id: "everforest-light", name: "everforest light", dark: false, bg: "#fdf6e3", bgAlt: "#efebd4", fg: "#5c6a72", muted: "#667476", accent: "#8da101", ok: "#35a77c", warn: "#dfa000", danger: "#f85552", blue: "#3a94c5"},
  {id: "kanagawa-lotus", name: "kanagawa lotus", dark: false, bg: "#f2ecbc", bgAlt: "#e5ddb0", fg: "#545464", muted: "#6d6a61", accent: "#4d699b", ok: "#6f894e", warn: "#cc6d00", danger: "#c84053", blue: "#4d699b"},
  {id: "one-light", name: "one light", dark: false, bg: "#fafafa", bgAlt: "#ebebec", fg: "#242529", muted: "#58585a", accent: "#5c78e2", ok: "#669f59", warn: "#a48819", danger: "#d36151", blue: "#2f5af3"},
  {id: "github-light", name: "github light", dark: false, bg: "#ffffff", bgAlt: "#f6f8fa", fg: "#1f2328", muted: "#59636e", accent: "#0969da", ok: "#1a7f37", warn: "#9a6700", danger: "#d1242f", blue: "#0969da"},
  {id: "ayu-light", name: "ayu light", dark: false, bg: "#fcfcfc", bgAlt: "#ececed", fg: "#5c6166", muted: "#717579", accent: "#3b9ee5", ok: "#85b304", warn: "#f1ad49", danger: "#ef7271", blue: "#3b9ee5"},
  {id: "solarized-light", name: "solarized light", dark: false, bg: "#fdf6e3", bgAlt: "#eee8d5", fg: "#586e75", muted: "#5f757c", accent: "#268bd2", ok: "#859900", warn: "#b58900", danger: "#dc322f", blue: "#268bd2"},
];
