import solid from "@solidjs/vite-plugin";
import { defineConfig } from "vite";

export default defineConfig({
  base: "./",
  plugins: [solid()],
  resolve: { dedupe: ["solid-js", "@solidjs/web", "@polymer-fe/frontend"] },
  build: { modulePreload: { polyfill: false } },
});
