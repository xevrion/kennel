// Keycaps. kennel is made for keyboard people, so keys show up wherever a
// key works, written the app's way: alt+g, ctrl+shift+t.

export function Key({ children, tone = "pane" }: { children: React.ReactNode; tone?: "pane" | "porch" }) {
  return (
    <kbd
      className={`inline-flex h-[18px] min-w-[18px] items-center justify-center rounded-(--radius-key) px-[5px] font-mono text-[10.5px] leading-none font-medium [font-variation-settings:'wdth'_87.5] ${
        tone === "porch"
          ? "bg-night/12 text-night/75 shadow-[inset_0_0_0_1px_rgb(12_12_13/0.18)]"
          : "bg-pane text-ash shadow-[inset_0_0_0_1px_var(--rule-hi),inset_0_-1px_0_rgb(0_0_0/0.45)]"
      }`}
    >
      {children}
    </kbd>
  );
}

export function Keys({ keys, tone }: { keys: string; tone?: "pane" | "porch" }) {
  return (
    // data-keys: page-keys.tsx finds every keycap of a held key by it.
    <span className="inline-flex items-center gap-[3px] align-middle" aria-label={keys} data-keys={keys}>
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
      aria-label={keys}
      data-keys={keys}
      className="inline-flex h-[18px] flex-none items-center rounded-[4px] bg-app-fg/[0.07] px-1.5 font-app text-[11.5px] leading-none font-medium text-app-muted shadow-[inset_0_0_0_1px_var(--app-edge)]"
    >
      {keys}
    </kbd>
  );
}
