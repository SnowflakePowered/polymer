import { fileURLToPath } from "node:url";
import solid from "@solidjs/vite-plugin";
import { themeWorker } from "@polymer-fe/theme-shell/worker";
import { defineConfig } from "vite";

export default defineConfig({
  base: "./",
  publicDir: "../sleipnir/public",
  plugins: [solid(), themeWorker(import.meta.url, ["files.ts"], ["CREDITS.md"])],
  resolve: {
    alias: { "solid-motion": fileURLToPath(new URL("./node_modules/solid-motion/src/index.tsx", import.meta.url)) },
    dedupe: ["solid-js", "@solidjs/web", "@polymer-fe/frontend"],
  },
  optimizeDeps: { exclude: ["solid-motion"] },
  build: { modulePreload: { polyfill: false } },
});
