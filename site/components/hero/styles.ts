import "./window.css";

// Class names in window.css, a plain (global) stylesheet with every class
// prefixed kw-.
const css = {
  row: "kw-row",
  rowName: "kw-row-name",
  ghost: "kw-ghost",
  jump: "kw-jump",
  enter: "kw-enter",
  entered: "kw-entered",
  added: "kw-added",
  markWake: "kw-mark-wake",
  markSleep: "kw-mark-sleep",
  keys: "kw-keys",
  lineIn: "kw-line-in",
  fadeIn: "kw-fade-in",
  swap: "kw-swap",
  content: "kw-content",
  picker: "kw-picker",
  popover: "kw-popover",
  bar: "kw-bar",
  toast: "kw-toast",
  scrim: "kw-scrim",
  hi: "kw-hi",
  pointer: "kw-pointer",
  pointerBody: "kw-pointer-body",
  ring: "kw-ring",
  press: "kw-press",
  ripple: "kw-ripple",
} as const;

export default css;
