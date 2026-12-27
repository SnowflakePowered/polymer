import "@polymer-fe/frontend";
import type { InputAction } from "@polymer-fe/frontend/navigation";
import type { ScreenLayout } from "@polymer-fe/theme-shell/game";
import { MenuStyle, type ShellScreen } from "@polymer-fe/theme-shell/menu";
import { ThemeShell, type ShellPreferences } from "@polymer-fe/theme-shell/shell";
import { ThemeStorage, type InstalledTheme } from "@polymer-fe/theme-shell/themes";
import { Home } from "./home";
import { Library, type Tile } from "./library";
import { Cocoon } from "./theme";

class Preferences implements ShellPreferences {
  theme = "";
  screens: ScreenLayout = "stacked";
  volume = 1;

  async load() {
    Object.assign(this, JSON.parse(await localStorage.getItem("silk.settings") ?? "{}"));
  }

  async save() {
    const { theme, screens, volume } = this;
    await localStorage.setItem("silk.settings", JSON.stringify({ theme, screens, volume }));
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
    window.addEventListener("resize", refresh);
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
        if (index >= home.offset && index < home.offset + home.columns * 2) {
          this.revision++;
          home.select(index);
        } else this.page(index);
      },
      themes: () => this.open(this.themesPage()),
    });
    this.host.append(home.node);
    this.replace(home);
    this.page(0);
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
    const limit = home.columns * 2;
    const offset = Math.floor(index / limit) * limit;
    const result = folder?.folder
      ? this.library.games(folder.folder, offset, limit)
      : this.library.folders().then(rows => ({ total: rows.length, tiles: rows.slice(offset, offset + limit) }));
    void result.then(({ total, tiles }) => {
      if (this.view !== home || revision !== this.revision) return;
      if (offset && offset >= total) return this.page(0, folder);
      this.folder = folder;
      home.show(folder ? "‹  " + folder.title : "Home", tiles, offset, total, Math.max(0, Math.min(index, total - 1)));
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
