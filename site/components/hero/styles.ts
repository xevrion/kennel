import "./window.css";

// Class names in window.css, a plain (global) stylesheet with every class
// prefixed kw-.
const css = {
  row: "kw-row",
  rowBody: "kw-row-body",
  bar: "kw-bar",
  enter: "kw-enter",
  entered: "kw-entered",
  added: "kw-added",
  markWake: "kw-mark-wake",
  markSleep: "kw-mark-sleep",
  mb: "kw-mb",
  keys: "kw-keys",
  lineIn: "kw-line-in",
  fadeIn: "kw-fade-in",
  swap: "kw-swap",
  content: "kw-content",
  picker: "kw-picker",
  scrim: "kw-scrim",
  option: "kw-option",
  hi: "kw-hi",
  glow: "kw-glow",
  pointer: "kw-pointer",
  pointerBody: "kw-pointer-body",
  ring: "kw-ring",
  press: "kw-press",
  ripple: "kw-ripple",
} as const;

export default css;
