import type { ScreenLayout } from "@polymer-fe/theme-shell/game";
import type { ShellPreferences } from "@polymer-fe/theme-shell/shell";

export const sorting = [
  { value: "manual", label: "Manual" }, { value: "title", label: "A–Z" },
  { value: "recent", label: "Recently played" }, { value: "most", label: "Most played" },
  { value: "added", label: "Date added" }, { value: "platform", label: "Platform" },
];

export type Order = { by: string; reverse: boolean; foldersLast: boolean; manual: string[] };
export type Collection = { id: string; name: string; games: string[]; rule?: { key: string; value: string } };

export class Preferences implements ShellPreferences {
  theme = "";
  screens: ScreenLayout = "stacked";
  wiiUScreens: ScreenLayout = "stacked";
  volume = 1;
  musicVolume = 0.5;
  navigationHaptics = true;
  packs: Record<string, string> = {};
  rows = 2;
  pods = true;
  dock: string[] = [];
  columns = 0;
  view = "grid";
  paging = "scroll";
  labels = "show";
  presentation = "auto";
  splitPercent = 0;
  mode = "theme";
  appearance: Record<string, string | number | boolean> = {};
  private appearances: Record<string, { mode: string; values: Preferences["appearance"] }> = {};

  selectTheme(id: string) {
    if (id === this.theme) return;
    this.appearances[this.theme] = { mode: this.mode, values: this.appearance };
    this.theme = id;
    this.appearance = this.appearances[id]?.values ?? {};
    this.mode = this.appearances[id]?.mode ?? "theme";
  }

  orders: Record<string, Order> = {};
  names: Record<string, string> = {};
  saveProfiles: Record<string, string> = {};
  covers: Record<string, string> = {};
  folders: Collection[] = [];
  pins: string[] = [];
  hiddenFolders: string[] = ["hidden", "unplayed", "most_played", "newly_added", "random"];
  showTitles = false;
  clock24 = false;
  keyboardLayout = "auto";
  private writes = Promise.resolve();
  private stale = new Set<string>();

  order(id: string): Order {
    const defaults: Record<string, string> = { home: "manual", recent: "recent", most_played: "most", newly_added: "added", random: "manual" };
    return this.orders[id] ??= { by: defaults[id] ?? "title", reverse: false, foldersLast: false, manual: [] };
  }

  async load() {
    Object.assign(this, JSON.parse(await localStorage.getItem("silk.settings") ?? "{}"));
  }

  cover(key: string, url?: string) {
    const previous = this.covers[key]?.match(/^theme-data:\/\/\/(art-[a-z0-9]+\.(?:png|jpe?g|webp))$/i);
    if (previous && url !== this.covers[key]) this.stale.add(previous[1]);
    if (url) this.covers[key] = url;
    else delete this.covers[key];
  }

  save() {
    const { writes, stale, ...settings } = this;
    const data = JSON.stringify(settings);
    this.stale = new Set();
    const write = async () => {
      await localStorage.setItem("silk.settings", data);
      if (!stale.size) return;
      const directory = await navigator.storage.getDirectory();
      for (const name of stale) await directory.removeEntry(name).catch(error => console.warn("silk: artwork cleanup", error));
    };
    this.writes = writes.then(write, write);
    return this.writes;
  }
}
