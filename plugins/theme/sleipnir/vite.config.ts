import { defineConfig } from "vite";

export default defineConfig({
  base: "./",
  resolve: { dedupe: ["@polymer-fe/frontend", "fflate"] },
  build: { modulePreload: { polyfill: false } },
});
