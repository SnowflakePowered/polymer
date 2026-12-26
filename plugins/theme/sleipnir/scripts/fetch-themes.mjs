import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdtempSync, rmSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";

const themes = [
  { name: "es2-simple", git: "https://github.com/mmatyas/pegasus-theme-es2-simple" },
  { name: "flixnet", git: "https://github.com/mmatyas/pegasus-theme-flixnet" },
  { name: "grid", git: "https://github.com/mmatyas/pegasus-theme-grid" },
  { name: "gameos", git: "https://github.com/PlayingKarrde/gameOS" },
];
const data = process.platform === "win32" ? process.env.APPDATA
  : process.platform === "darwin" ? join(homedir(), "Library", "Application Support")
  : process.env.XDG_DATA_HOME ?? join(homedir(), ".local", "share");
const storage = join(data, ".polymer", "storage", "plugins", "sleipnir", "resources");

for (const theme of themes) {
  const target = join(storage, theme.name);
  if (existsSync(target)) continue;
  const checkout = mkdtempSync(join(tmpdir(), "pegasus-theme-"));
  execFileSync("git", ["clone", "--depth", "1", theme.git, checkout], { stdio: "inherit" });
  rmSync(join(checkout, ".git"), { recursive: true, force: true });
  cpSync(checkout, target, { recursive: true });
  rmSync(checkout, { recursive: true, force: true });
}
