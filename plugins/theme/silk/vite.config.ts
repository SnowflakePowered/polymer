import { themeWorker } from "@polymer-fe/theme-shell/worker";
import { defineConfig } from "vite";

export default defineConfig({
  base: "./",
  publicDir: "../sleipnir/public",
  plugins: [themeWorker(import.meta.url, ["files.ts"], ["CREDITS.md"])],
  resolve: { dedupe: ["@polymer-fe/frontend"] },
  build: { modulePreload: { polyfill: false } },
});
