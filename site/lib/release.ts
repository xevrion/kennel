import { REPO } from "./sections";

// The release the page offers, in one place. On launch day (and every
// release after) change VERSION and the line in ANNOUNCEMENT; the download
// links follow. The file names are the ones .github/workflows/release.yml,
// desktop/packaging/release.sh and desktop/packaging/appimage/build.sh
// write, so they change only if those do.

export const VERSION = "0.1.0";

// The pill above the headline. Its text is one constant so it can be
// changed in one place; it links to the release's notes on GitHub, which
// are the changelog's section for that version.
export const ANNOUNCEMENT = {
  text: `kennel ${VERSION} is out`,
  href: `${REPO}/releases/tag/v${VERSION}`,
};

// releases/latest/download/<name> always serves the newest release's file,
// as long as its name has the version in it that VERSION says.
const latest = (name: string) => `${REPO}/releases/latest/download/${name}`;

export type Os = "macos" | "windows" | "linux";

export type Asset = { label: string; note: string; href: string };

export const DOWNLOADS: Record<Os, { name: string; assets: Asset[] }> = {
  macos: {
    name: "macOS",
    assets: [
      {
        label: "kennel.app",
        note: "Apple silicon and Intel, .zip",
        href: latest(`kennel-${VERSION}-macos-universal.zip`),
      },
    ],
  },
  windows: {
    name: "Windows",
    assets: [{ label: "kennel-desktop.exe", note: "x64, .zip", href: latest(`kennel-${VERSION}-windows-x86_64.zip`) }],
  },
  linux: {
    name: "Linux",
    assets: [
      { label: ".tar.xz", note: "Any distro, x86_64", href: latest(`kennel-desktop-${VERSION}-linux-x86_64.tar.xz`) },
      { label: ".AppImage", note: "Any distro, no install", href: latest(`kennel-${VERSION}-linux-x86_64.AppImage`) },
      { label: ".deb", note: "Debian, Ubuntu", href: latest(`kennel_${VERSION}_amd64.deb`) },
      { label: ".rpm", note: "Fedora, openSUSE", href: latest(`kennel-${VERSION}-1.x86_64.rpm`) },
    ],
  },
};

export const OSES: Os[] = ["macos", "windows", "linux"];

// The visitor's system. The server can't know, so it renders null and the
// button says "Download kennel" until the browser says which. A phone or a
// tablet can't run kennel (an iPhone says "Mac OS X", Android "Linux"), so
// it gets null too: the hero shows it the handoff instead.
export function detectOs(): Os | null {
  const ua = navigator.userAgent.toLowerCase();
  if (/iphone|ipad|android|mobile/.test(ua)) return null;
  // An iPad asking for the desktop site says "Macintosh", but has a touch
  // screen no Mac has.
  if (/macintosh|mac os x/.test(ua)) return navigator.maxTouchPoints > 1 ? null : "macos";
  if (ua.includes("windows")) return "windows";
  if (/linux|x11|cros|bsd/.test(ua)) return "linux";
  return null;
}
