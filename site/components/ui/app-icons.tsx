import type { LucideIcon } from "lucide-react";

// Icons inside drawings of the app: the same set the app draws. kennel's own
// (desktop/assets/icons) are Lucide icons at a 1.75 stroke, and the rest come
// from gpui-component, which bundles Lucide too, so here they are Lucide's
// (lucide-react, ISC License, Copyright (c) Lucide Contributors) at kennel's
// stroke. The agent glyphs and the spinner are kennel's own, in marks.tsx.
//
// Sizes are the app's (desktop/src/ui/style.rs): 16 in buttons, rows and
// fields, 14 for chevrons and a toast's close, 12 inside a keycap, 18
// leading a header or a toast.

export const ICON = 16;
export const ICON_SM = 14;
export const ICON_XS = 12;
export const ICON_LG = 18;

export function Icon({ of: Of, size = ICON, className = "" }: { of: LucideIcon; size?: number; className?: string }) {
  return <Of aria-hidden width={size} height={size} strokeWidth={1.75} className={`flex-none ${className}`} />;
}

// A finished turn you haven't looked at yet: the app's 7 px done dot, in
// its own blue (never amber, which means waiting on you), in a 14 px box.
export function UnseenPip({ className = "" }: { className?: string }) {
  return (
    <span aria-hidden className={`flex size-3.5 flex-none items-center justify-center ${className}`}>
      <span className="size-[7px] rounded-full bg-app-unseen" />
    </span>
  );
}
