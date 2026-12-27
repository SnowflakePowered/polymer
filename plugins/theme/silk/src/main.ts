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
  presentation = "auto";
  splitPercent = 0;

  async load() {
    Object.assign(this, JSON.parse(await localStorage.getItem("silk.settings") ?? "{}"));
  }

  async save() {
    const { theme, screens, volume, rows, presentation, splitPercent } = this;
    await localStorage.setItem("silk.settings", JSON.stringify({ theme, screens, volume, rows, presentation, splitPercent }));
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
      activate: tile => this.activate(tile),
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
    const update = () => {
      this.view?.resize();
      this.page(this.view?.cursor ?? 0);
      void this.preferences.save();
    };
    return [
      { kind: "slider", label: "Grid rows", value: this.preferences.rows, min: 1, max: 5, step: 1, format: String,
        change: value => { this.preferences.rows = value; update(); } },
      { kind: "choice", label: "Home layout", value: this.preferences.presentation,
        choices: [{ value: "auto", label: "Automatic" }, { value: "split", label: "Split hero" }, { value: "wallpaper", label: "Wallpaper" }],
        change: value => { this.preferences.presentation = value; update(); } },
      { kind: "choice", label: "Hero split", value: String(this.preferences.splitPercent),
        choices: [0, 35, 40, 45, 50, 55, 60, 65, 70].map(value => ({ value: String(value), label: value ? value + "%" : "Automatic" })),
        change: value => { this.preferences.splitPercent = Number(value); update(); } },
    ];
  }

  private activate(tile: Tile) {
    if (tile.folder) {
      this.homeIndex = this.view!.cursor;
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
    const { offset, limit } = home.range(index, folder !== this.folder);
    const result = folder?.folder
      ? this.library.games(folder.folder, offset, limit)
      : this.library.folders().then(rows => ({ total: rows.length, tiles: rows.slice(offset, offset + limit) }));
    void result.then(({ total, tiles }) => {
      if (this.view !== home || revision !== this.revision) return;
      if (offset && offset >= total) return this.page(0, folder);
      this.folder = folder;
      home.show(folder?.title ?? "", tiles, offset, total, Math.max(0, Math.min(index, total - 1)));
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

  protected suspend() {}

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
