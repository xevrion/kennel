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
  content: "kw-content",
  picker: "kw-picker",
  option: "kw-option",
  glow: "kw-glow",
  pointer: "kw-pointer",
  ring: "kw-ring",
  press: "kw-press",
  ripple: "kw-ripple",
} as const;

export default css;
