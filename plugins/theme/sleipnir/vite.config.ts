import { themeWorker } from "@polymer-fe/theme-shell/worker";
import { defineConfig } from "vite";

export default defineConfig({
  base: "./",
  plugins: [themeWorker(import.meta.url, ["files.ts", "repositories.ts"])],
  resolve: { dedupe: ["@polymer-fe/frontend"] },
  build: { modulePreload: { polyfill: false } },
});
