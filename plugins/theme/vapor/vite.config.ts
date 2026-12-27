import solid from "@solidjs/vite-plugin";
import { defineConfig } from "vite";
import { arkPopupIds } from "../ark-popup-ids.ts";

export default defineConfig({
  base: "./",
  plugins: [arkPopupIds, solid()],
  resolve: { dedupe: ["solid-js", "@solidjs/web", "@polymer-fe/frontend"] },
  build: { modulePreload: { polyfill: false } },
});
