import type { MenuEntry, MenuPage } from "@polymer-fe/theme-shell/menu";
import type { InstalledTheme } from "@polymer-fe/theme-shell/themes";
import { SilkStorage, parts } from "./storage";
import { Cocoon } from "./theme";
import { Pods } from "./pods";
import { createSignal, onCleanup, Show } from "solid-js";

export class ThemeMix implements MenuPage {
  readonly title = "Themes";
  private storage?: SilkStorage;
  private options?: Record<string, InstalledTheme[]>;
  private revision = 0;
  private base: string;
  private selected: Record<string, string>;
  private status = createSignal("Loading themes…");
  private preview = createSignal<Cocoon>();

  constructor(private source: SilkStorage, private themes: InstalledTheme[], packs: Record<string, string>,
    private manage: MenuPage, private playing: () => string, private refresh: () => void,
    private apply: (storage: SilkStorage, packs: Record<string, string>) => void) {
    this.base = source.current?.id ?? "";
    this.selected = { ...packs };
    if (packs.smart_folders) {
      for (const key of ["icons", "logos", "heroes"]) this.selected[key] ??= packs.smart_folders;
      delete this.selected.smart_folders;
    }
    void this.load();
  }

  private async load() {
    try {
      this.options = await this.source.choices();
      await this.update();
    } catch (error) {
      this.status[1](String(error));
      this.refresh();
    }
  }

  private async update() {
    const request = ++this.revision;
    this.storage = undefined;
    this.status[1]("Loading preview…");
    const storage = new SilkStorage(this.source.format);
    const theme = this.themes.find(row => row.id === this.base);
    try {
      if (theme) await storage.load(theme);
      await Promise.all([storage.scanMusic(), storage.mount(this.selected)]);
      if (request !== this.revision) return;
      const preview = new Cocoon(storage);
      this.preview[1](preview);
      this.storage = storage;
      this.status[1](preview.musicPack && !storage.tracks(preview.musicPack).length
        ? "Update the theme or import your Cocoon folder for music." : "");
    } catch (error) {
      if (request === this.revision) this.status[1](String(error));
    }
    this.refresh();
  }

  private select(key: string, value: string) {
    if (key === "base") {
      this.base = value;
      this.selected = {};
    } else if (value) this.selected[key] = value;
    else delete this.selected[key];
    void this.update();
  }

  private choice(key: string, label: string, options: InstalledTheme[]): MenuEntry & { dropdown: true } {
    const base = key === "base";
    const choices = base ? [{ label: "Silk", value: "" }]
      : [{ label: "Theme default", value: "" }, { label: key === "music" ? "Off" : "Built-in", value: "-" }];
    for (const item of options) choices.push({ label: item.name, value: item.id });
    const value = base ? this.base : this.selected[key] ?? "";
    return { kind: "choice", dropdown: true, label, choices, value: choices.some(c => c.value === value) ? value : "",
      change: value => this.select(key, value) };
  }

  get entries(): MenuEntry[] {
    if (!this.options) return [{ kind: "action", label: this.status[0](), run: () => void this.load() }];
    return [
      this.choice("base", "Themes", this.themes),
      ...Object.entries(parts).map(([key, label]) => this.choice(key, label, this.options![key])),
      { kind: "action", label: "Import music folder", run: () => void this.importMusic() },
      { kind: "action", label: "Reset components", run: () => this.select("base", this.base) },
      { kind: "action", label: "Apply theme", run: () => this.commit() },
      ...this.manage.entries.filter(entry => ["Download themes", "Install theme from zip", "Install theme from folder", "Remove theme"].includes(entry.label)),
    ];
  }

  private async importMusic() {
    try {
      const imported = await this.source.importMusic();
      const linked = this.preview[0]()?.musicPack;
      if (linked && imported.includes(linked)) delete this.selected.music;
      else if (imported.length === 1) this.selected.music = "local:" + imported[0];
      await this.load();
    } catch (error) {
      if ((error as Error).name !== "AbortError") this.status[1](String(error));
      this.refresh();
    }
  }

  commit() {
    if (this.storage) this.apply(this.storage, this.selected);
  }

  Preview = () => {
    const [track, setTrack] = createSignal(this.playing());
    const timer = setInterval(() => setTrack(this.playing()), 1000);
    onCleanup(() => clearInterval(timer));
    const [theme] = this.preview, [status] = this.status;
    const folders = ["favorites", "recent", "all", "by_platform/gba", "by_platform/wii", "by_platform/gcn"];
    return <div class="mix-side">
      <Show keyed when={theme()} fallback={<div class="mix-sample" />}>{sample => {
        const wallpaper = sample.wallpaper(false, true);
        return <div class="mix-sample" ref={el => sample.apply(el)}
          style={{ "background-image": wallpaper ? 'url("' + wallpaper + '")' : undefined }}>
          {Pods.tiles().slice(0, folders.length).map((tile, i) => {
            const folder = sample.asset("smart_folders/" + folders[i] + "/icon");
            return <div data-folder={folder ? "" : undefined}><img src={folder ?? tile.art!} /></div>;
          })}
        </div>;
      }}</Show>
      <div class="mix-caption">{status() || "Choose each element, then apply your theme."}</div>
      <div class="mix-caption"><Show when={track()}>{name => "Playing · " + name()}</Show></div>
    </div>;
  };
}
