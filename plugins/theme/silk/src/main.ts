import "@polymer-fe/frontend";
import type { InputAction } from "@polymer-fe/frontend/navigation";
import type { EntryResult } from "@polymer-fe/frontend/text-input";
import type { TextInputRequest } from "@polymer-fe/frontend";
import { MenuOverlay, type MenuEntry } from "@polymer-fe/theme-shell/menu";
import { ThemeShell } from "@polymer-fe/theme-shell/shell";
import { ThemeStorage, type InstalledTheme } from "@polymer-fe/theme-shell/themes";
import { Screen } from "./screen";
import { Flutterkey } from "./keyboard";
import { Home } from "./home";
import type { Shortcut } from "./dock";
import { Library, type Tile } from "./library";
import { Cocoon } from "./theme";
import { Editor } from "./editor";
import { Preferences, sorting } from "./preferences";
import { SilkMenu } from "./menu";
import { Settings, type Change } from "./settings";

class Silk extends ThemeShell<Screen, Home> {
  declare protected preferences: Preferences;
  private library!: Library;
  private editor!: Editor;
  private settings: Settings;
  private parent = "home";
  private items: Tile[] = [];
  private homeIndex = 0;
  private revision = 0;
  private refreshTimer = 0;
  private moving?: { tile: Tile; original: number };
  private loading = false;
  private dirty = false;

  constructor(host: HTMLElement) {
    super(host, new Screen(host), new ThemeStorage({
      owner: "silk", builtIn: "Silk", index: ".silk-index.json", preload: ["theme.json"],
    }), new Preferences());
    this.settings = new Settings(this.preferences, () => this.library.theme, (change, cue) => {
      if (cue) this.screen.play(cue);
      this.change(change);
    });
    const refresh = () => {
      clearTimeout(this.refreshTimer);
      this.refreshTimer = setTimeout(() => void this.reload(), 150);
    };
    window.addEventListener("resize", () => {
      this.view?.resize();
      this.page(this.view?.cursor ?? 0, true);
    });
    window.addEventListener("keydown", event => {
      if (this.overlay || this.game || this.moving || event.repeat || event.defaultPrevented) return;
      if (event.key === "/" || event.key === "F3") this.search();
      if (event.key.toLowerCase() === "s") this.sort();
    });
    window.Polymer.library.addEventListener("contentchange", refresh);
    window.Polymer.library.addEventListener("metadatachange", refresh);
    this.router.fields.addEventListener("textinput", event => {
      const request = (event as CustomEvent<TextInputRequest>).detail;
      if (this.overlay instanceof Flutterkey) {
        this.router.fields.answerTextInput(request.id, { button: 1, text: null });
        this.overlay.node.focus();
        return;
      }
      this.keyboard(request.title || "Enter text", request.initialText ?? "", request.maxLength ?? null, (result, text) => {
        this.router.fields.answerTextInput(request.id, { button: result === "submit" ? 0 : 1, text: result === "submit" ? text : null });
      });
    });
  }

  protected async loaded() {
    this.browse();
  }

  protected browse() {
    if (this.view && this.preferences.theme === (this.storage.current?.id ?? "")) return;
    this.preferences.theme = this.storage.current?.id ?? "";
    this.mount();
    this.screen.load(this.library.theme);
    this.view?.show("", [], 0, 0, 0);
    void this.reload();
  }

  private mount() {
    const theme = new Cocoon(this.storage, this.preferences.appearance, this.preferences.mode);
    if (this.library) this.library.theme = theme;
    else this.library = new Library(this.preferences, theme);
    this.style = new SilkMenu(this.screen, theme, () => this.playing()?.title);
    window.Polymer.chrome.setStyle(this.style.chrome()).catch(error => console.warn("silk: chrome style", error));
    this.editor = new Editor(this.preferences, this.library, {
      play: name => this.screen.play(name),
      change: () => this.change("library"), refresh: () => this.refresh(), close: () => this.overlay?.close(),
      message: (title, error) => this.message(title, error),
      prompt: (title, value, save) => this.prompt(title, value, save),
      move: tile => this.arrange(tile), open: folder => this.enter(folder), launch: tile => this.activate(tile),
    });
    const home = new Home(theme, {
      navigate: () => this.screen.play("navigate"),
      back: () => this.back(), activate: (tile, index) => this.activate(tile, index),
      move: index => this.move(index), shortcut: name => this.shortcut(name),
      edit: () => this.edit(), sort: () => this.sort(), search: () => this.search(),
    }, this.preferences);
    if (this.view) this.host.insertBefore(home.node, this.view.node);
    else this.host.append(home.node);
    this.replace(home);
  }

  override message(title: string, error: unknown) {
    this.screen.play("error");
    if (!(this.overlay instanceof MenuOverlay)) return super.message(title, error);
    this.overlay.replace({ title, text: String(error), entries: [{ kind: "action", label: "OK", run: () => this.overlay?.close() }] });
  }

  private async reload() {
    if (this.moving || this.loading) {
      this.dirty = true;
      return;
    }
    this.loading = true;
    try {
      await this.library.load();
      if (this.moving) this.dirty = true;
      else this.rebuild();
    } catch (error) {
      this.message("Library unavailable", error);
    } finally {
      this.loading = false;
      if (this.dirty && !this.moving) {
        this.dirty = false;
        void this.reload();
      }
    }
  }

  private rebuild(id = this.view?.current?.id, fallback = this.view?.cursor ?? 0) {
    const folder = this.library.get(this.parent);
    if (!folder?.folder) this.parent = "home";
    else this.homeIndex = Math.max(0, this.library.roots.findIndex(tile => tile.id === this.parent));
    this.items = folder?.folder ? this.library.sorted(this.parent, folder.folder) : this.library.roots.slice();
    const index = id ? this.items.findIndex(tile => tile.id === id) : -1;
    this.page(index < 0 ? fallback : index, true);
    this.refresh();
  }

  private change(change: Change) {
    const current = this.view?.current;
    if (change === "appearance") this.mount();
    if (change === "layout") this.view?.resize();
    if (change !== "save") {
      if (change === "library" || change === "sort" && this.parent === "home") this.library.organize();
      this.rebuild(change === "sort" ? "" : current?.id, 0);
    }
    void this.preferences.save().catch(error => this.message("Settings", error));
  }

  private enter(folder: Tile) {
    this.parent = folder.id;
    this.screen.play("folder_open");
    this.rebuild("", 0);
  }

  private back() {
    if (this.moving) return this.finishMove(false);
    if (this.parent === "home") return;
    const id = this.parent;
    this.parent = "home";
    this.screen.play("folder_close");
    this.rebuild(id, this.homeIndex);
  }

  private shortcut(name: Shortcut) {
    if (this.moving) return this.finishMove(false);
    switch (name) {
      case "Home":
        this.screen.play(this.parent === "home" ? "select" : "folder_close");
        this.parent = "home";
        return this.rebuild("", 0);
      case "Themes": this.screen.play("select"); return this.open(this.themesPage());
      case "Main menu": return this.router.dispatch({ type: "pause", origin: "controller", sourceId: null, event: new Event("pause") });
      default: {
        const folder = this.library.get(name === "Favorites" ? "favorites" : "all");
        if (folder) this.enter(folder);
      }
    }
  }

  protected override keyboard(title: string, text: string, maxLength: number | null, finish: (result: EntryResult, text: string) => void) {
    const previous = this.overlay;
    const game = this.game;
    const restore = () => {
      this.overlay = previous;
      if (game && !this.game) previous?.close();
      this.syncMedia();
    };
    if (this.useSystemKeyboard) {
      return super.keyboard(title, text, maxLength, (result, value) => {
        restore();
        finish(result, value);
      });
    }
    this.overlay = new Flutterkey(this.screen, this.style, this.router, this.host, this.library.theme,
      this.preferences.keyboardLayout, title, text, maxLength, finish, restore);
    this.syncMedia();
  }

  private prompt(title: string, value: string, save: (text: string) => void) {
    this.overlay?.close();
    this.keyboard(title, value, 100, (result, text) => {
      if (result === "submit" && text.trim()) save(text.trim());
    });
  }

  private search() {
    if (this.moving || !this.library.get("all")) return;
    this.screen.play("silk_open_search");
    this.prompt("Search games", this.library.search, text => this.enter(this.library.find(text)));
  }

  private sort() {
    if (this.moving) return;
    this.screen.play("context_menu");
    this.open(this.settings.sort(this.parent));
  }

  private edit() {
    const tile = this.view?.current;
    if (this.moving) return this.finishMove(true);
    this.screen.play("open_edit");
    if (tile?.id === "setup") this.open(this.libraryFolders());
    else if (tile) this.open(this.editor.page(tile, this.parent));
    else this.open({ title: "Folders", entries: this.editor.folders() });
  }

  private arrange(tile: Tile) {
    const original = this.items.findIndex(item => item.id === tile.id);
    if (original < 0) return;
    this.screen.play("reorder_pickup");
    this.moving = { tile, original };
    this.view?.arrange(tile.title);
  }

  private finishMove(save: boolean) {
    this.screen.play(save ? "reorder_place" : "back");
    const moving = this.moving!;
    this.moving = undefined;
    this.view?.arrange();
    if (save) {
      const order = this.preferences.order(this.parent);
      order.by = "manual";
      order.reverse = order.foldersLast = false;
      order.manual = this.items.map(tile => tile.id);
      void this.preferences.save().catch(error => this.message("Move tile", error));
    }
    this.library.organize();
    this.rebuild(moving.tile.id, moving.original);
    if (this.dirty) {
      this.dirty = false;
      void this.reload();
    }
  }

  private move(index: number) {
    const { paging, view } = this.preferences;
    const shifted = this.view?.range(index, false).offset !== this.view?.offset;
    const page = view === "grid" && paging === "page" && shifted;
    this.screen.play(page ? "page_change" : view === "carousel" ? "silk_carousel_move" : "navigate");
    if (this.moving) {
      const from = this.items.findIndex(tile => tile.id === this.moving!.tile.id);
      this.items.splice(index, 0, ...this.items.splice(from, 1));
      this.page(index);
    } else if (this.view && !shifted) {
      this.revision++;
      this.view.select(index);
    } else this.page(index);
  }

  private activate(tile: Tile, index?: number) {
    if (this.moving) {
      if (index !== undefined && this.items[index]?.id === tile.id) this.move(index);
      this.finishMove(true);
    } else if (tile.id === "setup") {
      this.screen.play("select");
      this.open(this.libraryFolders());
    } else if (tile.folder) this.enter(tile);
    else if (tile.selected) {
      this.screen.play("launch");
      void this.launchPath(tile.selected.path, tile.title);
    } else this.message("Game unavailable", "No launchable was found for this game.");
  }

  private page(requested: number, reset = false) {
    const home = this.view;
    if (!home) return;
    const revision = ++this.revision;
    const total = this.items.length;
    const index = Math.max(0, Math.min(requested, total - 1));
    const folder = this.library.get(this.parent);
    const { offset, limit } = home.range(index, reset, !!folder);
    const rows = this.items.slice(offset, offset + limit);
    const roots = folder && this.preferences.view === "docket" ? this.library.roots.filter(tile => tile.folder) : [];
    const parent = roots.findIndex(tile => tile.id === folder?.id);
    if (folder && parent < 0 && this.preferences.view === "docket") roots.unshift(folder);
    const order = this.preferences.order(this.parent);
    const label = sorting.find(option => option.value === order.by)?.label ?? "Manual";
    void Promise.all(rows.map(tile => this.library.artwork(tile))).then(tiles => {
      if (this.view !== home || revision !== this.revision) return;
      home.show(folder?.title ?? "", tiles, offset, total, index, roots, Math.max(0, parent), label + (order.reverse ? " ↓" : ""));
    }).catch(error => this.message("Artwork unavailable", error));
  }

  protected mainEntries(appearance: MenuEntry, volume: MenuEntry, system: MenuEntry[]): MenuEntry[] {
    return [
      { kind: "action", label: "Search games", run: () => this.search() },
      { kind: "submenu", label: "Sort by", open: () => this.settings.sort(this.parent) },
      { kind: "action", label: "Edit selected tile", run: () => { this.overlay?.close(); this.edit(); } },
      Settings.section("Folders", () => this.editor.folders()),
      ...this.displayEntries(),
      { kind: "submenu", label: "Themes", open: () => this.themesPage() },
      volume, Settings.section("Polymer settings", () => [appearance, ...system]),
    ];
  }

  private displayEntries() {
    return [Settings.section("Grid & layout", () => this.settings.layout()), Settings.section("Appearance", () => this.settings.appearance())];
  }

  private playing() {
    const request = this.game?.instance?.request;
    const launch = request?.launchSet?.[request.initialDiscIndex ?? 0];
    const id = launch?.id ?? request?.launchable;
    return id ? this.library.playing(id) : undefined;
  }

  protected gameMenuEntries(): MenuEntry[] {
    const entries: MenuEntry[] = [Settings.section("Silk settings", () => this.displayEntries())];
    if (this.playing()) entries.unshift(Settings.section("Game & folders", () => {
      const tile = this.playing();
      return tile ? [...this.editor.quick(tile), ...this.editor.groups(tile)] : [];
    }));
    return entries;
  }

  protected input(action: InputAction) {
    if (action.type === "details") this.edit();
    else if (action.type === "option") this.sort();
    else return this.view?.handle(action) ?? false;
    return true;
  }

  protected themeChanged(theme: InstalledTheme) {
    this.preferences.theme = theme.id;
    void this.preferences.save();
    this.browse();
  }

  protected suspend(suspended: boolean) {
    if (this.view) this.view.effects.suspended = suspended;
    if (suspended && this.moving) this.finishMove(false);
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
