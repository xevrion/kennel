import type { NextConfig } from "next";

const nextConfig: NextConfig = {
  // Every page is plain HTML built ahead of time, so the site is a folder
  // (out/) that any static host serves for free, however many people come.
  // (Cache Components and partial prefetching need a server, so they're off.)
  output: "export",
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
