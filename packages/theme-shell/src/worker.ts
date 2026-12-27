import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Plugin } from "vite";

export function themeWorker(base: string, helpers: string[], assets: string[] = []): Plugin {
  const files = [
    ...["resources.ts", ...assets].map(name => [name, new URL(name, base)] as const),
    ...helpers.map(name => [name, new URL("../" + name, import.meta.url)] as const),
  ];
  return {
    name: "theme-resources",
    buildStart() {
      if (this.meta.watchMode) mkdirSync("dist", { recursive: true });
      for (const [fileName, path] of files) {
        this.addWatchFile(fileURLToPath(path));
        const source = readFileSync(path);
        if (this.meta.watchMode) writeFileSync("dist/" + fileName, source);
        else this.emitFile({ type: "asset", fileName, source });
      }
    },
  };
}
