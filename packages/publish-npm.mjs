import { spawnSync } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";

const names = ["types", "plugin-api", "frontend", "theme-shell", "controller-assets", "solid", "react", "vue"];
const read = name => JSON.parse(readFileSync(join(import.meta.dirname, name, "package.json"), "utf8"));
const npm = (args, options) => spawnSync("npm", args, { shell: process.platform === "win32", ...options }).status === 0;
const staging = mkdtempSync(join(tmpdir(), "polymer-fe-"));
const flags = process.argv.slice(2);

try {
  for (const name of names) {
    const { private: _, ...manifest } = read(name);
    if (npm(["view", `${manifest.name}@${manifest.version}`, "version"], { stdio: "ignore" })) {
      console.log(`${manifest.name}@${manifest.version} is already published`);
      continue;
    }
    for (const [dependency, source] of Object.entries(manifest.dependencies ?? {})) {
      if (source.startsWith("file:")) manifest.dependencies[dependency] = `^${read(basename(source)).version}`;
    }
    manifest.license = "MIT";
    manifest.repository = {
      type: "git",
      url: "git+https://github.com/SnowflakePowered/polymer.git",
      directory: `packages/${name}`,
    };
    const directory = join(staging, name);
    cpSync(join(import.meta.dirname, name), directory, {
      recursive: true,
      filter: source => basename(source) !== "node_modules",
    });
    writeFileSync(join(directory, "package.json"), `${JSON.stringify(manifest, null, 2)}\n`);
    if (!npm(["publish", "--access", "public", ...flags], { cwd: directory, stdio: "inherit" })) {
      throw new Error(`could not publish ${manifest.name}`);
    }
  }
} finally {
  rmSync(staging, { recursive: true, force: true });
}
