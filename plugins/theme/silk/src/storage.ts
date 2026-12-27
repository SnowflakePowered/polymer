import { ThemeStorage, type InstalledTheme } from "@polymer-fe/theme-shell/themes";

const audio = /\.(ogg|wav|mp3|m4a|flac|opus)$/i;

export const parts = {
  icon_overlays: "Icon overlays", icons: "Smart folder icons", logos: "Smart folder logos",
  heroes: "Smart folder heroes", music: "Background music", sounds: "Sound effects",
  main: "Main wallpaper", external: "External wallpaper", colors: "Colors", settings: "Display settings",
};

export class SilkStorage extends ThemeStorage {
  private packs = new Map<string, ThemeStorage>();
  private local = new Map<string, string[]>();
  private musicId?: string;

  override async installed() {
    return (await super.installed()).filter(item => !item.resourceId.startsWith("asset-"));
  }

  async choices() {
    const items = await super.installed();
    const options: Record<string, InstalledTheme[]> = {};
    for (const key of Object.keys(parts)) options[key] = [];
    for (const item of items) {
      const source = new ThemeStorage(this.format);
      try { await source.load(item); }
      catch (error) { console.warn("silk: loading", item.name, error); continue; }
      const keys = new Set([...source.paths()].map(path => SilkStorage.component(path)));
      const data = JSON.parse(source.source("theme.json") ?? "{}");
      if (data.settings) keys.add("settings");
      if (data.color_scheme || data.theme_mode) keys.add("colors");
      if (data.wallpaper_main) keys.add("main");
      if (data.wallpaper_external) keys.add("external");
      for (const key of keys) options[key]?.push(item);
    }
    for (const id of this.local.keys()) {
      options.music.push({ id: "local:" + id, resourceId: id, name: id.replace(/-[a-f0-9]{6,}$/i, "").replaceAll("-", " ") });
    }
    return options;
  }

  async scanMusic() {
    const root = await (await this.folder()).getDirectoryHandle(".music").catch(() => null);
    if (!root) return;
    this.local.clear();
    for await (const [id, pack] of root.entries()) {
      if (pack.kind !== "directory") continue;
      const tracks: string[] = [];
      for await (const [name, file] of (pack as FileSystemDirectoryHandle).entries()) {
        if (file.kind === "file" && audio.test(name)) tracks.push("theme-data:///.music/" + encodeURIComponent(id) + "/" + encodeURIComponent(name));
      }
      if (tracks.length) this.local.set(id, tracks.sort());
    }
  }

  async importMusic() {
    const source = await showDirectoryPicker();
    const folder = await source.getDirectoryHandle("music").catch(() => source);
    const root = await (await this.folder()).getDirectoryHandle(".music", { create: true });
    const id = source.name;
    const target = await root.getDirectoryHandle(id, { create: true });
    let count = 0;
    for await (const [name, handle] of folder.entries()) {
      if (handle.kind !== "file" || !audio.test(name)) continue;
      const track = await (handle as FileSystemFileHandle).getFile();
      const out = await (await target.getFileHandle(name, { create: true })).createWritable();
      await track.stream().pipeTo(out);
      count++;
    }
    if (!count) throw new Error("No supported music files found in this folder.");
    await this.scanMusic();
    return "local:" + id;
  }

  async mount(packs: Record<string, string>) {
    const selected = Object.entries(packs);
    const installed = selected.length ? await super.installed() : [];
    const sources = new Map<string, ThemeStorage>();
    const mounted = new Map<string, ThemeStorage>();
    for (const [type, id] of selected) {
      const item = installed.find(row => row.id === id);
      if (!item && id !== "-" && !id.startsWith("local:")) continue;
      let pack = sources.get(id);
      if (!pack) {
        pack = new ThemeStorage(this.format);
        if (item) await pack.load(item);
        sources.set(id, pack);
      }
      mounted.set(type, pack);
    }
    this.packs = mounted;
    this.musicId = packs.music;
  }

  static component(path: string) {
    const [group] = path.split("/");
    if (group === "smart_folders") {
      const type = path.split("/").at(-1)?.split(".")[0];
      return type === "hero" ? "heroes" : type === "logo" ? "logos" : "icons";
    }
    if (group === "wallpapers") return /\/(external|top)\b/i.test(path) ? "external" : "main";
    return group;
  }

  assetSource(path: string) {
    return this.packs.get(SilkStorage.component(path)) ?? this.packs.get(path.split("/")[0]) ?? this;
  }

  tracks(link?: string) {
    if (this.musicId?.startsWith("local:")) return this.local.get(this.musicId.slice(6)) ?? [];
    const source = this.assetSource("music");
    const files = [...source.paths()].filter(path => /^music\//i.test(path) && audio.test(path)).sort();
    if (files.length) return files.map(path => source.url(path));
    return !this.musicId && link ? this.local.get(link) ?? [] : [];
  }
}
