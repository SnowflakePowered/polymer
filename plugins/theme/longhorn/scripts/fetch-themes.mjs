import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";

const gitlab = path => `https://gitlab.com/es-de/emulationstation-de/-/archive/master/emulationstation-de-master.zip?path=${path}`;
const themes = [
  { name: "carbon", git: "https://github.com/fabricecaruso/es-theme-carbon" },
  { name: "analogue-3d-menu-es-de", git: "https://github.com/seanfletchr/analogue-3d-menu-es-de" },
  { name: "linear-es-de", zip: gitlab("themes/linear-es-de"), folder: "themes/linear-es-de" },
  { name: "modern-es-de", zip: gitlab("themes/modern-es-de"), folder: "themes/modern-es-de" },
];
const data = process.platform === "win32" ? process.env.APPDATA
  : process.platform === "darwin" ? join(homedir(), "Library", "Application Support")
  : process.env.XDG_DATA_HOME ?? join(homedir(), ".local", "share");
const storage = join(data, ".polymer", "storage", "plugins", "longhorn", "resources");
const bundled = join(import.meta.dirname, "..", "public", "esde", "linear-es-de");

async function download(theme, target) {
  const checkout = mkdtempSync(join(tmpdir(), "es-theme-"));
  if (theme.git) {
    execFileSync("git", ["clone", "--depth", "1", theme.git, checkout], { stdio: "inherit" });
    rmSync(join(checkout, ".git"), { recursive: true, force: true });
    cpSync(checkout, target, { recursive: true });
  } else {
    const archive = join(checkout, "theme.zip");
    writeFileSync(archive, Buffer.from(await (await fetch(theme.zip)).arrayBuffer()));
    execFileSync("tar", ["-xf", archive, "-C", checkout], { stdio: "inherit" });
    const root = readdirSync(checkout).find(name => name !== "theme.zip");
    cpSync(join(checkout, root, theme.folder), target, { recursive: true });
  }
  rmSync(checkout, { recursive: true, force: true });
}

for (const theme of themes) {
  const target = join(storage, theme.name);
  if (!existsSync(target)) await download(theme, target);
}
if (!existsSync(bundled)) cpSync(join(storage, "linear-es-de"), bundled, { recursive: true });
const files = readdirSync(bundled, { recursive: true, withFileTypes: true }).filter(entry => entry.isFile())
  .map(entry => join(entry.parentPath, entry.name).slice(bundled.length + 1).replaceAll("\\", "/"));
writeFileSync(`${bundled}.json`, JSON.stringify(files));
