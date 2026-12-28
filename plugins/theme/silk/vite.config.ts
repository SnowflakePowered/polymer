import solid from "@solidjs/vite-plugin";
import { themeWorker } from "@polymer-fe/theme-shell/worker";
import { defineConfig } from "vite";

export default defineConfig({
  base: "./",
  publicDir: "../sleipnir/public",
  plugins: [solid(), themeWorker(import.meta.url, ["files.ts"], ["CREDITS.md"])],
  resolve: {
    dedupe: ["solid-js", "@solidjs/web", "@polymer-fe/frontend"],
  },
  optimizeDeps: { exclude: ["solid-motion"] },
  build: { modulePreload: { polyfill: false } },
});
