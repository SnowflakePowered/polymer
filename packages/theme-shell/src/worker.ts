import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";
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
      for (const [fileName, path] of files) {
        this.addWatchFile(fileURLToPath(path));
        const source = readFileSync(path);
        if (this.meta.watchMode) {
          const output = "dist/" + fileName;
          mkdirSync(dirname(output), { recursive: true });
          writeFileSync(output, source);
        } else this.emitFile({ type: "asset", fileName, source });
      }
    },
  };
}
