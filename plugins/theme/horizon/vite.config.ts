import { existsSync } from "node:fs";
import solid from "@solidjs/vite-plugin";
import { defineConfig } from "vite";

const switchFont = "Nintendo_Switch_UI_Font.ttf";
const hasSwitchFont = existsSync(new URL(`./public/fonts/${switchFont}`, import.meta.url));

export default defineConfig({
  base: "./",
  define: { "import.meta.env.HORIZON_FONT": JSON.stringify(hasSwitchFont ? switchFont : "BIZUDPGothic-Regular.ttf") },
  plugins: [solid(), hasSwitchFont && {
    name: "horizon-switch-font",
    enforce: "pre",
    transform(css, id) {
      if (!id.endsWith("/ui/tokens.css")) return;
      return `@font-face { font-family: 'Nintendo Switch UI'; src: url('/fonts/${switchFont}') format('truetype'); font-display: swap; }
${css}`;
    },
  }],
  resolve: { conditions: ["solid2", "module", "browser", "development|production"], dedupe: ["solid-js", "@solidjs/web", "@polymer-fe/frontend"] },
  build: { modulePreload: { polyfill: false } },
});
