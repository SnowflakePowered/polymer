import { themeWorker } from "@polymer-fe/theme-shell/worker";
import solid from "@solidjs/vite-plugin";
import { defineConfig } from "vite";

export default defineConfig({
  base: "./",
  plugins: [solid(), themeWorker(import.meta.url, ["files.ts", "src/xml.ts"], ["manifest.ts"])],
  resolve: { dedupe: ["solid-js", "@solidjs/web", "@polymer-fe/frontend"] },
  build: { modulePreload: { polyfill: false } },
});
