import { readFileSync, mkdirSync, writeFileSync } from "node:fs";
import { defineConfig } from "vite";

export default defineConfig({
  base: "./",
  publicDir: "../sleipnir/public",
  plugins: [{
    name: "theme-resources",
    buildStart() {
      const source = readFileSync(new URL("../../../packages/theme-shell/resources.ts", import.meta.url));
      if (this.meta.watchMode) {
        mkdirSync("dist", { recursive: true });
        writeFileSync("dist/resources.ts", source);
      } else {
        const credits = readFileSync(new URL("../horizon/src/assets/platforms/CREDITS.md", import.meta.url), "utf8");
        this.emitFile({ type: "asset", fileName: "CREDITS.md", source: credits.split("\nLogos from")[0] });
        this.emitFile({ type: "asset", fileName: "resources.ts", source });
      }
    },
  }],
  resolve: { dedupe: ["@polymer-fe/frontend"] },
  build: { modulePreload: { polyfill: false } },
});
