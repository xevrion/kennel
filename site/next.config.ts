import type { NextConfig } from "next";

const nextConfig: NextConfig = {
  // Every page is plain HTML built ahead of time, so the site is a folder
  // (out/) that any static host serves for free, however many people come.
  // (Cache Components and partial prefetching need a server, so they're off.)
  output: "export",
  // The page's stylesheet goes inside the HTML instead of beside it, so a
  // phone on a slow network paints from the first response rather than
  // waiting one more round trip for the CSS (0.3 s sooner in a throttled
  // phone test). The site is one page, so a separate, cached stylesheet
  // would save a returning visitor little.
  experimental: { inlineCss: true },
  // `bun dev` shared for review through a Cloudflare quick tunnel.
  allowedDevOrigins: ["*.trycloudflare.com"],
  turbopack: {
    rules: {
      // Tailwind for the plain stylesheets only: a *.module.css file keeps
      // Next's own handling, so its class names come back as a map.
      "*.css": {
        condition: { not: { path: /\.module\.css$/ } },
        loaders: ["@tailwindcss/turbopack"],
        as: "*.css",
      },
    },
  },
};

export default nextConfig;
