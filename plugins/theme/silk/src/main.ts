import "@polymer-fe/frontend";
import type { InputAction } from "@polymer-fe/frontend/navigation";
import type { ScreenLayout } from "@polymer-fe/theme-shell/game";
import { MenuStyle, type MenuEntry, type ShellScreen } from "@polymer-fe/theme-shell/menu";
import { ThemeShell, type ShellPreferences } from "@polymer-fe/theme-shell/shell";
import { ThemeStorage, type InstalledTheme } from "@polymer-fe/theme-shell/themes";
import { Home } from "./home";
import type { Shortcut } from "./dock";
import { Library, type Tile } from "./library";
import { Cocoon } from "./theme";

class Preferences implements ShellPreferences {
  theme = "";
  screens: ScreenLayout = "stacked";
  volume = 1;
  rows = 3;
  columns = 0;
  view = "grid";
  paging = "scroll";
  labels = "show";
  presentation = "auto";
  splitPercent = 0;

  async load() {
    Object.assign(this, JSON.parse(await localStorage.getItem("silk.settings") ?? "{}"));
  }

  async save() {
    await localStorage.setItem("silk.settings", JSON.stringify(this));
  }
}

class Screen implements ShellScreen {
  get width() { return window.innerWidth; }
  get height() { return window.innerHeight; }
  volume = 1;
  theme?: Cocoon;
  private sound = document.createElement("audio");

  font() { return "Roboto"; }

  play(name: string) {
    const url = this.theme?.asset("sounds/" + name, ["ogg", "wav", "mp3", "m4a", "flac"]);
    if (!url) return;
    this.sound.setAttribute("src", url);
    this.sound.volume = this.volume * this.theme!.number("sfx_volume", 1);
    void this.sound.play().catch(error => console.warn("silk: sound", error));
  }
}

class Silk extends ThemeShell<Screen, Home> {
  declare protected preferences: Preferences;
  private library!: Library;
  private folder: Tile | null = null;
  private homeIndex = 0;
  private revision = 0;
  private refreshTimer = 0;

  constructor(host: HTMLElement) {
    super(host, new Screen(), new ThemeStorage({
      owner: "silk", localOnly: true, index: ".silk-index.json", preload: ["theme.json"],
    }), new Preferences());
    const refresh = () => {
      clearTimeout(this.refreshTimer);
      this.refreshTimer = setTimeout(() => this.page(this.view?.cursor ?? 0), 150);
    };
    window.addEventListener("resize", () => {
      this.view?.resize();
      refresh();
    });
    window.Polymer.library.addEventListener("contentchange", refresh);
    window.Polymer.library.addEventListener("metadatachange", refresh);
  }

  protected async loaded() {
    if (!this.storage.current) this.browse();
  }

  protected browse() {
    const id = this.storage.current?.id ?? "";
    if (this.view && this.preferences.theme === id) return;
    this.preferences.theme = id;
    const theme = this.screen.theme = new Cocoon(this.storage);
    this.library = new Library(theme);
    this.style = new MenuStyle(this.screen, theme.menu());
    this.homeIndex = 0;
    this.folder = null;
    const home = new Home(theme, {
      back: () => {
        if (!this.folder) return;
        this.screen.play("folder_close");
        this.page(this.homeIndex, null);
      },
      activate: (tile, index) => this.activate(tile, index),
      move: index => {
        this.screen.play("navigate");
        if (home.range(index, false).offset === home.offset) {
          this.revision++;
          home.select(index);
        } else this.page(index);
      },
      shortcut: name => this.shortcut(name),
    }, this.preferences);
    this.host.append(home.node);
    this.replace(home);
    this.page(0);
  }

  private shortcut(name: Shortcut) {
    switch (name) {
      case "Home": return this.page(0, null);
      case "Themes": return this.open(this.themesPage());
      case "Main menu": return this.router.dispatch({ type: "pause", origin: "controller", sourceId: null, event: new Event("pause") });
      default: {
        this.homeIndex = name === "Favorites" ? 1 : 0;
        this.page(0, this.library.collections()[this.homeIndex]);
      }
    }
  }

  protected menuEntries(): MenuEntry[] {
    const shell = this;
    const update = () => {
      this.view?.resize();
      this.page(this.view?.cursor ?? 0);
      void this.preferences.save();
    };
    return [
      { kind: "choice", label: "Home view", value: this.preferences.view,
        choices: [{ value: "grid", label: "Grid" }, { value: "cover", label: "Cover Flow" },
          { value: "carousel", label: "Carousel" }, { value: "docket", label: "Docket" }],
        change: value => { this.preferences.view = value; update(); } },
      { kind: "submenu", label: "Layout settings", open: () => ({
        title: "Layout settings", get entries() { return shell.layouts(update); },
      }) },
    ];
  }

  private layouts(update: () => void): MenuEntry[] {
    return [
      { kind: "slider", label: "Grid rows", value: this.preferences.rows, min: 1, max: 5, step: 1, format: String,
        change: value => { this.preferences.rows = value; update(); } },
      { kind: "slider", label: "Grid columns", value: this.preferences.columns, min: 0, max: 12, step: 1,
        format: value => value ? String(value) : "Automatic", change: value => { this.preferences.columns = value; update(); } },
      { kind: "choice", label: "Grid navigation", value: this.preferences.paging,
        choices: [{ value: "scroll", label: "Continuous" }, { value: "page", label: "Pages" }],
        change: value => { this.preferences.paging = value; update(); } },
      { kind: "choice", label: "One-row labels", value: this.preferences.labels,
        choices: [{ value: "show", label: "Show" }, { value: "hide", label: "Hide" }],
        change: value => { this.preferences.labels = value; update(); } },
      { kind: "choice", label: "Screen layout", value: this.preferences.presentation,
        choices: [{ value: "auto", label: "Automatic" }, { value: "split", label: "Split hero" }, { value: "wallpaper", label: "Wallpaper" },
          { value: "hero", label: "Hero as wallpaper" }, { value: "stacked", label: "Dual · Stacked" },
          { value: "beside", label: "Dual · Side by side" }],
        change: value => { this.preferences.presentation = value; update(); } },
      { kind: "choice", label: "Hero split", value: String(this.preferences.splitPercent),
        choices: [0, 35, 40, 45, 50, 55, 60, 65, 70].map(value => ({ value: String(value), label: value ? value + "%" : "Automatic" })),
        change: value => { this.preferences.splitPercent = Number(value); update(); } },
    ];
  }

  private activate(tile: Tile, index: number) {
    if (tile.folder) {
      this.homeIndex = index;
      this.screen.play("folder_open");
      this.page(0, tile);
    } else if (tile.selected) {
      this.screen.play("launch");
      void this.launchPath(tile.selected.path, tile.title);
    }
  }

  private page(index: number, folder = this.folder) {
    const home = this.view;
    if (!home) return;
    const revision = ++this.revision;
    const { offset, limit } = home.range(index, folder !== this.folder, !!folder);
    const roots = folder && this.preferences.view === "docket" ? this.library.folders() : [];
    const result = folder?.folder
      ? this.library.games(folder.folder, offset, limit)
      : this.library.folders().then(rows => ({ total: rows.length, tiles: rows.slice(offset, offset + limit) }));
    void Promise.all([result, roots]).then(([{ total, tiles }, folders]) => {
      if (this.view !== home || revision !== this.revision) return;
      if (offset && offset >= total) return this.page(0, folder);
      this.folder = folder;
      home.show(folder?.title ?? "", tiles, offset, total, Math.max(0, Math.min(index, total - 1)), folders, this.homeIndex);
    }).catch(error => {
      if (this.view === home && revision === this.revision) this.message("Library unavailable", error);
    });
  }

  protected input(action: InputAction) {
    if (action.type === "details") {
      this.open(this.themesPage());
      return true;
    }
    return this.view?.handle(action) ?? false;
  }

  protected themeChanged(theme: InstalledTheme) {
    this.preferences.theme = theme.id;
    void this.preferences.save();
    this.browse();
  }

  protected suspend(suspended: boolean) {
    if (this.view) this.view.effects.suspended = suspended;
  }

  protected async selected() {
    return this.view?.current?.selected ?? null;
  }

  protected consoleName() {
    return this.view?.current?.selected ? this.view.current.subtitle : undefined;
  }
}

const host = document.getElementById("screen")!;
void new Silk(host).start().catch(error => {
  host.textContent = "Silk could not start. " + String(error);
  console.error("silk: startup", error);
});
