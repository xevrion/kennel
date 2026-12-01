// Keycaps. Kennel is made for keyboard people, so keys show up wherever a
// key works. A key is given the way keys.json writes it ("alt+g",
// "ctrl+shift+t") and shown the way the app shows it on Linux: a capital
// first, Alt+G, Ctrl+Shift+T, Esc.

// One part of a key as its cap reads: "alt" is Alt, "g" is G, "f1" is F1,
// "cmd" is ⌘.
export function keyLabel(part: string): string {
  if (part === "cmd") return "⌘";
  if (part.length === 1 || /^f\d+$/.test(part)) return part.toUpperCase();
  return part.charAt(0).toUpperCase() + part.slice(1);
}

// A whole key as one label: "alt+shift+z" is Alt+Shift+Z.
export function comboLabel(keys: string): string {
  return keys.split("+").map(keyLabel).join("+");
}

export function Key({ children, tone = "pane" }: { children: React.ReactNode; tone?: "pane" | "porch" }) {
  return (
    <kbd
      className={`inline-flex h-[18px] min-w-[18px] items-center justify-center rounded-(--radius-key) px-[5px] font-mono text-[10.5px] leading-none font-medium [font-variation-settings:'wdth'_87.5] ${
        tone === "porch"
          ? "bg-night/12 text-night/75 shadow-[inset_0_0_0_1px_rgb(12_12_13/0.18)]"
          : "bg-pane text-ash shadow-[inset_0_0_0_1px_var(--rule-hi),inset_0_-1px_0_rgb(0_0_0/0.45)]"
      }`}
    >
      {typeof children === "string" ? keyLabel(children) : children}
    </kbd>
  );
}

export function Keys({ keys, tone }: { keys: string; tone?: "pane" | "porch" }) {
  return (
    // data-keys: page-keys.tsx finds every keycap of a held key by it.
    <span className="inline-flex items-center gap-[3px] align-middle" aria-label={comboLabel(keys)} data-keys={keys}>
      {keys.split("+").map((k, i) => (
        <Key key={`${k}-${i}`} tone={tone}>
          {k}
        </Key>
      ))}
    </span>
  );
}

// A key as the app shows it inside a drawing of the app: one combo in one
// soft-cornered chip (style.rs R_KEYCAP), 18 px tall, in the app's colours.
export function AppKeys({ keys }: { keys: string }) {
  return (
    <kbd
      aria-label={comboLabel(keys)}
      data-keys={keys}
      className="inline-flex h-[18px] flex-none items-center rounded-[4px] bg-app-fg/[0.07] px-1.5 font-app text-[11.5px] leading-none font-medium text-app-muted shadow-[inset_0_0_0_1px_var(--app-edge)]"
    >
      {comboLabel(keys)}
    </kbd>
  );
}
