"use client";

import { useEffect, useState } from "react";

// The repo's star count, read by the visitor's browser from GitHub's public
// API, once per tab (kept in sessionStorage), shared by everything on the
// page that shows it. Until it arrives, and when it can't (rate limited,
// offline, the repo still private), it is null and nothing shows: no
// placeholder, no zero.

const API = "https://api.github.com/repos/xevrion/kennel";
const KEY = "kennel-stars";

let pending: Promise<number | null> | null = null;

function cached(): number | null {
  try {
    const n = Number(sessionStorage.getItem(KEY));
    return Number.isFinite(n) && n > 0 ? n : null;
  } catch {
    return null;
  }
}

function load(): Promise<number | null> {
  pending ??= fetch(API, { headers: { Accept: "application/vnd.github+json" } })
    .then((r) => (r.ok ? r.json() : null))
    .then((repo) => {
      const n = typeof repo?.stargazers_count === "number" ? repo.stargazers_count : null;
      if (n !== null) {
        try {
          sessionStorage.setItem(KEY, String(n));
        } catch {}
      }
      return n;
    })
    .catch(() => null);
  return pending;
}

export function useStars() {
  const [stars, setStars] = useState<number | null>(null);
  useEffect(() => {
    const hit = cached();
    if (hit !== null) {
      // A cached count lands on the next frame, not during hydration.
      const id = requestAnimationFrame(() => setStars(hit));
      return () => cancelAnimationFrame(id);
    }
    let live = true;
    load().then((n) => live && setStars(n));
    return () => {
      live = false;
    };
  }, []);
  return stars;
}

// 999, 1.2k, 18.9k, 120k.
export function formatStars(n: number) {
  if (n < 1000) return String(n);
  const k = n / 1000;
  return `${k < 100 ? (Math.floor(k * 10) / 10).toString() : Math.floor(k).toString()}k`;
}
