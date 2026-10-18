// The kennel logo: the app icon and the word, always lowercase, in Funnel
// Display 600 at -0.04em. The word is 0.72x the icon (24px icon, about 17px
// type) with 0.36x of the icon between them. Clear space: a quarter of the
// icon on every side (BRAND.md, "Logo").

export function Wordmark({
  size = 24,
  word = true,
  className = "",
}: {
  /** The icon's size in px; the word follows at 0.7x. */
  size?: number;
  word?: boolean;
  className?: string;
}) {
  return (
    <span className={`inline-flex items-center ${className}`} style={{ gap: size * 0.36 }}>
      {/* eslint-disable-next-line @next/next/no-img-element */}
      <img src="/kennel.svg" alt="" width={size} height={size} className="flex-none" style={{ width: size, height: size }} />
      {word && (
        <span
          className="font-display leading-none font-semibold text-chalk"
          style={{ fontSize: size * 0.72, letterSpacing: "-0.04em" }}
        >
          kennel
        </span>
      )}
    </span>
  );
}

// The porch dot: kennel's full stop. Ends the hero headline and the final
// call to action, nowhere else. A real circle (not a coloured period), sized
// to the period of the text it ends, sitting on the baseline. With `halo` it
// sends out its ring twice after the line lands, then rests.
export function PorchDot({ halo = true, delay = 900 }: { halo?: boolean; delay?: number }) {
  return (
    <span aria-hidden className="relative ml-[0.06em] inline-block size-[0.15em] rounded-full bg-porch align-baseline">
      {halo && (
        <span
          className="halo absolute -inset-[0.05em] rounded-full border-[0.03em] border-porch"
          style={{ animationDelay: `${delay}ms` }}
        />
      )}
    </span>
  );
}
