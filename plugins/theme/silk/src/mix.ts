import type { MenuEntry, MenuPage } from "@polymer-fe/theme-shell/menu";
import type { InstalledTheme } from "@polymer-fe/theme-shell/themes";
import { SilkStorage, parts } from "./storage";
import { Cocoon } from "./theme";
import { Pods } from "./pods";
import { Glyph } from "./glyph";

export class ThemeMix implements MenuPage {
  readonly title = "Themes";
  private storage?: SilkStorage;
  private options?: Record<string, InstalledTheme[]>;
  private revision = 0;
  private base: string;
  private selected: Record<string, string>;
  private status = "Loading themes…";
  private preview?: Cocoon;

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
      this.status = String(error);
      this.refresh();
    }
  }

  private async update() {
    const request = ++this.revision;
    this.storage = undefined;
    this.status = "Loading preview…";
    const storage = new SilkStorage(this.source.format);
    const theme = this.themes.find(row => row.id === this.base);
    try {
      if (theme) await storage.load(theme);
      await Promise.all([storage.scanMusic(), storage.mount(this.selected)]);
      if (request !== this.revision) return;
      this.preview = new Cocoon(storage);
      this.storage = storage;
      this.status = "";
    } catch (error) {
      if (request === this.revision) this.status = String(error);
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
    if (!this.options) return [{ kind: "action", label: this.status, run: () => void this.load() }];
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
      this.selected.music = await this.source.importMusic();
      await this.load();
    } catch (error) {
      if ((error as Error).name !== "AbortError") this.status = String(error);
      this.refresh();
    }
  }

  commit() {
    if (this.storage) this.apply(this.storage, this.selected);
  }

  decorate(panel: HTMLElement, title: HTMLElement) {
    panel.classList.add("mix");
    const apply = document.createElement("div");
    apply.className = "mix-apply";
    apply.append(Glyph.hint("Y"), Glyph.icon("check"));
    apply.addEventListener("click", () => this.commit());
    title.append(apply);
    const side = document.createElement("div");
    side.className = "mix-side";
    const sample = document.createElement("div");
    sample.className = "mix-sample";
    const theme = this.preview;
    if (theme) {
      theme.apply(sample);
      const wallpaper = theme.wallpaper(false, true);
      if (wallpaper) sample.style.backgroundImage = 'url("' + wallpaper + '")';
      for (const [i, tile] of Pods.tiles().entries()) {
        const cell = document.createElement("div");
        const img = document.createElement("img");
        const folder = theme.asset("smart_folders/" + ["favorites", "recent", "all", "by_platform/gba", "by_platform/wii", "by_platform/gcn"][i] + "/icon");
        cell.toggleAttribute("data-folder", !!folder);
        img.setAttribute("src", folder ?? tile.art!);
        cell.append(img);
        sample.append(cell);
      }
    }
    const caption = document.createElement("div");
    caption.className = "mix-caption";
    caption.textContent = this.status || "Choose each element, then apply your theme.";
    side.append(sample, caption);
    const now = document.createElement("div");
    now.className = "mix-caption";
    const update = () => {
      const track = this.playing();
      now.textContent = track ? "Playing · " + track : "";
      if (now.isConnected) setTimeout(update, 1000);
    };
    side.append(now);
    requestAnimationFrame(update);
    panel.append(side);
  }
}
