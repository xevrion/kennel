import type { Metadata } from "next";
import Link from "next/link";
import { ButtonLink } from "@/components/ui/button";
import { Arrow } from "@/components/ui/arrow";
import { Wordmark } from "@/components/ui/wordmark";
import { REPO } from "@/lib/sections";

// The page for an address that isn't one. The static export writes it as
// 404.html, which Cloudflare Pages serves with a 404 status. It is never
// indexed, and it is one dark window with the way back: night, one
// lamplit word, no porch light (nothing here needs you).

// Next marks this page noindex on its own; it only has to drop the front
// page's canonical, which would claim this page is the front page.
export const metadata: Metadata = {
  title: "Page not found",
  alternates: { canonical: null },
};

export default function NotFound() {
  return (
    <main className="grid min-h-dvh place-items-center px-4 py-16">
      <div className="flex w-full max-w-[34rem] flex-col items-center text-center">
        <Link href="/" aria-label="Kennel home" className="rounded-(--radius-control)">
          <Wordmark size={32} />
        </Link>
        <p className="t-label mt-12 text-smoke">404</p>
        <h1 className="t-hero mt-3 text-[clamp(2rem,1.4rem+2.4vw,3rem)] text-balance text-chalk">
          No tab at this address
        </h1>
        <p className="t-lede mt-4 max-w-[36ch] text-pretty">
          The page may have moved, or the link has a typo. Everything Kennel does is on the front page.
        </p>
        <div className="mt-9 flex flex-wrap items-center justify-center gap-3">
          <ButtonLink href="/" trail={<Arrow dir="right" className="size-4" />}>
            Back to Kennel
          </ButtonLink>
          <ButtonLink href={REPO} kind="quiet" trail={<Arrow dir="up-right" className="size-4" />}>
            Kennel on GitHub
          </ButtonLink>
        </div>
      </div>
    </main>
  );
}
