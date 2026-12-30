import type { LaunchDownload } from "@polymer-fe/frontend/launch";
import type { MappingHost } from "@polymer-fe/theme-shell/mapping";
import { controllerMapping } from "./controllers";
import { LaunchCover } from "./launch";
import { Integrations } from "./integrations";
import { ThemeMix } from "./mix";
import { AppDrawer } from "./apps";
import { Activity } from "./activity";
import "@polymer-fe/frontend";
import type { InputAction } from "@polymer-fe/frontend/navigation";
import type { EntryResult } from "@polymer-fe/frontend/text-input";
import type { AchievementUnlock, TextInputRequest } from "@polymer-fe/frontend";
import { MenuOverlay, type MenuEntry } from "@polymer-fe/theme-shell/menu";
import { ThemeShell } from "@polymer-fe/theme-shell/shell";
import type { InstalledTheme } from "@polymer-fe/theme-shell/themes";
import { Screen } from "./screen";
import { Flutterkey } from "./keyboard";
import { Downloads } from "./catalog";
import { Store } from "./store";
import { Info } from "./info";
import { LaunchProgress, Notifications } from "./panels";
import { Home } from "./home";
import type { Shortcut } from "./dock";
import { Library, type Tile } from "./library";
import { Cocoon } from "./theme";
import { SilkStorage } from "./storage";
import { Editor } from "./editor";
import { Pods } from "./pods";
import { Preferences } from "./preferences";
import { SilkMenu } from "./menu";
import { Settings, type Change } from "./settings";

class Silk extends ThemeShell<Screen, Home> {
  declare protected storage: SilkStorage;
  declare protected preferences: Preferences;
  private library!: Library;
  private launchProgress?: LaunchProgress;
  private activity = new Activity(this.host, () => this.screen.play("notification"));
  private downloads = new Downloads(async () => { this.themes = await this.storage.installed(); },
    (...args) => this.activity.announce(...args));
  private integrations = new Integrations({
    refresh: () => this.refresh(),
    back: () => { if (this.overlay instanceof MenuOverlay) this.overlay.back(); },
    edit: (label, value, submit) => this.keyboard(label, value, 1024, (result, text) => {
      if (result === "submit") submit(text);
    }),
    report: (title, text, failed) => this.activity.announce("integration:" + title, title, text, failed),
  });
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

  constructor(host: HTMLElement, preferences = new Preferences()) {
    super(host, new Screen(host, preferences), new SilkStorage({
      owner: "silk", builtIn: "Silk", index: ".silk-index.json", preload: ["theme.json", ".silk-music.json"],
    }), preferences);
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
      if (this.overlay || this.launchProgress || this.game || this.moving || event.repeat || event.defaultPrevented) return;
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
    await Promise.all([this.storage.scanMusic(), this.storage.mount(this.preferences.packs)]);
    this.browse();
  }

  protected browse() {
    if (this.view && this.preferences.theme === (this.storage.current?.id ?? "")) return;
    this.preferences.selectTheme(this.storage.current?.id ?? "");
    this.mount();
    this.screen.load(this.library.theme);
    this.view?.show("", [], 0, 0, 0);
    void this.reload();
  }

  private mount() {
    const theme = new Cocoon(this.storage, this.preferences.appearance, this.preferences.mode);
    if (this.library) this.library.theme = theme;
    else this.library = new Library(this.preferences, theme);
    this.activity.theme(theme);
    this.style = new SilkMenu(this.screen, theme, () => this.game ? null : this.view, () => this.panelHost());
    window.Polymer.chrome.setStyle(this.style.chrome()).catch(error => console.warn("silk: chrome style", error));
    this.editor = new Editor(this.preferences, this.library, {
      play: name => this.screen.play(name),
      change: () => this.change("library"), refresh: () => this.refresh(), close: () => this.overlay?.close(),
      message: (title, error) => this.message(title, error),
      prompt: (title, value, save) => this.prompt(title, value, save),
      input: (title, value, save) => this.keyboard(title, value, 512, (result, text) => {
        if (result === "submit") save(text);
      }),
      move: tile => this.arrange(tile), open: folder => this.enter(folder), launch: tile => this.activate(tile),
    });
    const home = new Home(theme, {
      navigate: () => this.screen.play("navigate"),
      loadTiles: (offset, limit) => this.artwork(offset, limit),
      page: () => this.screen.play("page_change"),
      scroll: () => this.screen.play("log_scroll_tick"),
      back: () => this.back(), activate: (tile, index) => this.activate(tile, index),
      move: index => this.move(index), shortcut: (name, slot) => this.shortcut(name, slot),
      info: () => this.info(), notifications: () => this.notifications(),
      accounts: () => {
        if (this.overlay || this.moving) return;
        this.screen.play("select");
        this.open(this.integrations.accounts());
      },
      edit: () => this.edit(), zoom: delta => {
        if (!this.overlay && !this.game && !this.moving) this.settings.zoom(delta);
      },
    }, this.preferences, this.activity.count);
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

  private pods(slot?: number) {
    const select = (id: string) => {
      this.overlay?.close();
      if (slot === undefined) {
        const pod = Pods.items.find(([name]) => "pod:" + name === id);
        if (pod) this.shortcut(pod[1]);
      } else {
        this.preferences.dock[slot] = id;
        this.change("appearance");
      }
    };
    const entries = Pods.tiles().map((tile): MenuEntry => ({ kind: "action", label: tile.title, run: () => select(tile.id) }));
    if (slot !== undefined && this.preferences.dock[slot]) entries.push({ kind: "action", label: "Clear", run: () => select("") });
    this.open({ title: slot === undefined ? "Pods" : "Add shortcut", horizontal: true, entries });
  }

  private shortcut(name: Shortcut, slot?: number) {
    if (this.moving) return this.finishMove(false);
    switch (name) {
      case "Home":
        this.screen.play(this.parent === "home" ? "select" : "folder_close");
        this.parent = "home";
        return this.rebuild("", 0);
      case "All apps": {
        const android = window.Polymer.android;
        if (!android || this.overlay) return;
        this.screen.play("folder_open");
        this.overlay = new AppDrawer(this.panelHost(), android, (query, update) => {
          this.keyboard("Search", query, 100, (result, value) => update(result === "submit" ? value : query), update);
        });
        this.syncMedia();
        return;
      }
      case "Themes": this.screen.play("select"); return this.downloadThemes();
      case "Main menu": return this.mainMenu();
      case "Settings": return this.mainMenu("Settings", 1);
      case "Data management":
        this.screen.play("select");
        return this.open({ title: name, entries: this.dataManagementEntries() });
      case "Pods": return this.pods(slot);
      case "Search": return this.search();
      case "Folders": return this.open({ title: "Folders", entries: this.editor.folders() });
      default: {
        const folder = this.library.get(name === "Favorites" ? "favorites" : name === "Recently played" ? "recent" : "all");
        if (folder) this.enter(folder);
      }
    }
  }

  protected override keyboard(title: string, text: string, maxLength: number | null, finish: (result: EntryResult, text: string) => void, change?: (text: string) => void, field?: HTMLElement | null) {
    const previous = this.overlay;
    const game = this.game;
    const restore = () => {
      this.overlay = previous;
      if (game && !this.game) previous?.close();
      this.syncMedia();
    };
    this.overlay = new Flutterkey(this.screen, this.style, this.router, this.host, this.library.theme,
      this.preferences.keyboardLayout, title, text, maxLength, finish, restore, this.useSystemKeyboard, change, field);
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

  protected override launchCover(title: string) {
    this.screen.play("launch");
    const home = this.view?.current?.title === title ? this.view : undefined;
    return new LaunchCover(home, title, this.library.theme);
  }

  protected override showLaunchDownload(progress: LaunchDownload | null) {
    this.activity.launching = progress?.notification;
    if (!progress) {
      this.launchProgress?.close();
      this.launchProgress = undefined;
      this.syncMedia();
      return;
    }
    if (!this.launchProgress) {
      this.launchProgress = new LaunchProgress(this.panelHost());
      this.suspend(true);
    }
    this.launchProgress.update(progress);
  }

  private panelHost() {
    return {
      host: this.host, screen: this.screen, router: this.router, style: this.style, theme: this.library.theme,
      closed: () => { this.overlay = null; this.syncMedia(); },
    };
  }

  protected override themesPage() {
    return new ThemeMix(this.storage, this.themes, this.preferences.packs, super.themesPage(), () => this.screen.playing, () => this.refresh(), (storage, packs) => {
      this.overlay?.close();
      this.replace(null);
      this.storage = storage;
      this.preferences.packs = { ...packs };
      this.preferences.selectTheme(storage.current?.id ?? "");
      if (packs.colors) this.preferences.mode = "theme";
      this.browse();
      void this.preferences.save();
    });
  }

  protected override async useTheme(theme: InstalledTheme) {
    await this.storage.load(theme);
    this.preferences.packs = {};
    await Promise.all([this.storage.scanMusic(), this.storage.mount({})]);
    this.overlay?.close();
    this.replace(null);
    this.themeChanged(theme);
  }

  protected override downloadThemes() {
    this.overlay?.close();
    this.overlay = new Store(this.panelHost(), {
      current: this.storage.current?.id, packs: this.preferences.packs, downloads: this.downloads,
      local: () => {
        this.overlay?.close();
        this.open(this.themesPage());
      },
      updated: async () => { this.themes = await this.storage.installed(); },
      search: (value, change) => this.keyboard("Search themes", value, 100, (result, text) => {
        if (result === "submit") change(text);
      }),
      apply: async item => {
        const id = item.id;
        const category = item.metadata?.category;
        if (category) {
          const packs = this.preferences.packs;
          if (packs[category] === id) delete packs[category];
          else packs[category] = id;
          await this.storage.mount(packs);
          this.overlay?.close();
          const current = this.view?.current?.id;
          this.mount();
          this.screen.load(this.library.theme);
          this.library.organize();
          this.rebuild(current);
          await this.preferences.save();
          return;
        }
        this.themes = await this.storage.installed();
        const theme = this.themes.find(row => row.id === id);
        if (!theme) throw new Error("The theme is no longer installed.");
        await this.useTheme(theme);
      },
    });
    this.syncMedia();
  }

  override achievement(unlock: AchievementUnlock) {
    this.activity.achievement(unlock);
  }

  private info() {
    const tile = this.view?.current;
    const icon = this.view?.preview()?.icon;
    if (this.overlay || this.moving || !tile || !icon) return;
    this.screen.play("select");
    this.overlay = new Info(this.panelHost(), tile, icon, this.achievements, () => this.activate(tile));
    this.syncMedia();
  }

  private notifications() {
    if (this.overlay || !this.view || this.moving) return;
    this.screen.play("select");
    const host = this.panelHost();
    this.activity.read();
    this.overlay = new Notifications({ ...host, closed: () => { this.activity.read(); host.closed(); } },
      this.preferences.clock24, this.activity, () => this.open(this.mappingMenu()));
    this.syncMedia();
  }

  private edit() {
    const tile = this.view?.current;
    if (this.moving) return this.finishMove(true);
    this.screen.play("context_menu");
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
    const shifted = this.view?.range(index, false).first !== this.view?.first;
    const page = view === "grid" && paging === "page" && shifted;
    this.screen.play(page ? "page_change" : view === "carousel" ? "silk_carousel_move" : "navigate");
    if (this.moving) {
      const from = this.items.findIndex(tile => tile.id === this.moving!.tile.id);
      this.items.splice(index, 0, ...this.items.splice(from, 1));
      this.page(index);
    } else if (this.view && !shifted && !this.view.panned) {
      this.revision++;
      this.view.select(index);
    } else this.page(index);
  }

  private activate(tile: Tile, index?: number) {
    if (this.moving) {
      if (index !== undefined && this.items[index]?.id === tile.id) this.move(index);
      this.finishMove(true);
    } else if (tile.id.startsWith("pod:")) {
      const pod = Pods.items.find(([name]) => "pod:" + name === tile.id);
      if (pod) this.shortcut(pod[1]);
    } else if (tile.id === "setup") {
      this.screen.play("select");
      this.open(this.libraryFolders());
    } else if (tile.folder) this.enter(tile);
    else if (tile.selected) {
      void this.launchPath(tile.selected.path, tile.title);
    } else this.message("Game unavailable", "No launchable was found for this game.");
  }

  private artwork(offset: number, limit: number) {
    return Promise.all(this.items.slice(offset, offset + limit).map(tile => this.library.artwork(tile)));
  }

  private page(requested: number, reset = false) {
    const home = this.view;
    if (!home) return;
    const revision = ++this.revision;
    const total = this.items.length;
    const index = Math.max(0, Math.min(requested, total - 1));
    const folder = this.library.get(this.parent);
    const { first, offset, limit } = home.range(index, reset, !!folder);
    const roots = folder && this.preferences.view === "docket" ? this.library.roots.filter(tile => tile.folder) : [];
    const parent = roots.findIndex(tile => tile.id === folder?.id);
    if (folder && parent < 0 && this.preferences.view === "docket") roots.unshift(folder);
    void this.artwork(offset, limit).then(tiles => {
      if (this.view !== home || revision !== this.revision) return;
      home.show(folder?.title ?? "", tiles, offset, total, index, roots, Math.max(0, parent), first, !reset && !this.moving);
    }).catch(error => this.message("Artwork unavailable", error));
  }

  protected override mappingPage(host: MappingHost) {
    return controllerMapping(host, this.consoleName());
  }

  protected mainEntries(appearance: MenuEntry, volume: MenuEntry, system: MenuEntry[], title: string): MenuEntry[] {
    const action = (label: string, run: () => void): MenuEntry => ({
      kind: "action", label, run: () => { this.overlay?.close(); run(); },
    });
    if (title === "Settings") {
      const sections = [
        ...this.displayEntries(),
        Settings.section("Library & data", () => [Settings.section("Folders", () => this.editor.folders()), ...system.slice(0, 2)]),
        Settings.section("Integrations", () => this.integrations.entries()),
        Settings.section("System & advance", () => [
          volume.kind === "slider" ? { ...volume, value: Math.round(this.screen.volume * 100) } : volume,
          this.musicSlider(), appearance, ...system.slice(4).filter(entry => entry.label !== "Plugins"),
        ]),
        { kind: "submenu" as const, label: "About Silk", open: () => ({
          title: "About Silk", text: "Silk for Polymer\nInspired by Cocoon FE 3.13", entries: [
            { kind: "submenu" as const, label: "Themes", open: () => this.themesPage() },
          ],
        }) },
      ];
      return [{ kind: "action", label: "Search", run: () => this.searchSettings(sections) }, ...sections];
    }
    return [
      ...(this.view?.current?.selected ? [this.editor.emulator(this.view.current)] : []),
      ...(window.Polymer.android ? [action("Apps", () => this.shortcut("All apps"))] : []),
      action("Manage folders", () => this.shortcut("Folders")),
      Settings.section("New", () => this.editor.folders().slice(0, 2)),
      { kind: "submenu", label: "Sort", open: () => this.settings.sort(this.parent) },
      action("Search", () => this.search()),
      action("Edit grid", () => this.edit()),
      action("Silk settings", () => this.shortcut("Settings")),
    ];
  }

  private searchSettings(sections: MenuEntry[]) {
    const menu = this.overlay;
    if (!(menu instanceof MenuOverlay)) return;
    this.keyboard("Search settings", "", 80, (result, value) => {
      const query = value.trim().toLowerCase();
      if (result !== "submit" || !query) return;
      const entries = () => sections.flatMap(section => {
        const children = section.kind === "submenu" ? section.open().entries : [];
        return [section, ...children].filter(entry => entry.label.toLowerCase().includes(query));
      });
      menu.push({ title: "Search results", text: entries().length ? undefined : "No matching settings",
        get entries() { return entries(); } });
    }, undefined, menu.node.querySelector(".settings .search"));
  }

  private musicSlider(): MenuEntry {
    return { kind: "slider", label: "Background music volume", value: Math.round(this.preferences.musicVolume * 100),
      min: 0, max: 100, step: 5, format: value => value + "%", change: value => {
        this.screen.background(!!this.game, this.preferences.musicVolume = value / 100);
        void this.preferences.save();
      } };
  }

  private displayEntries() {
    return [
      Settings.section("Look & feel", () => [
        { kind: "submenu", label: "Themes", open: () => this.themesPage() }, ...this.settings.appearance(),
      ]),
      Settings.section("Grid & layout", () => [
        Settings.section("Grid settings", () => this.settings.layout()),
        Settings.section("Icon settings", () => this.settings.icons()),
        Settings.section("Dock settings", () => this.settings.dock()),
        Settings.section("Animation settings", () => this.settings.animation()),
        Settings.section("Hero artwork", () => this.settings.hero()),
      ]),
    ];
  }

  private playing() {
    const request = this.game?.instance?.request;
    const launch = request?.launchSet?.[request.initialDiscIndex ?? 0];
    const id = launch?.id ?? request?.launchable;
    return id ? this.library.playing(id) : undefined;
  }

  protected override gameMenuEntries(resume: MenuEntry, options: () => MenuEntry[], shader: MenuEntry, quit: MenuEntry, suspend?: MenuEntry): MenuEntry[] {
    const entries: MenuEntry[] = [Settings.section("Silk settings", () => this.displayEntries())];
    if (this.playing()) entries.unshift(Settings.section("Game & folders", () => {
      const tile = this.playing();
      return tile ? [...this.editor.quick(tile), ...this.editor.groups(tile)] : [];
    }));
    return [resume, shader, quit, ...(suspend ? [suspend] : []), ...options(), ...entries];
  }

  protected input(action: InputAction) {
    return this.view?.handle(action) ?? false;
  }

  protected themeChanged(theme: InstalledTheme) {
    this.preferences.selectTheme(theme.id);
    void this.preferences.save();
    this.browse();
  }

  protected suspend(suspended: boolean) {
    this.screen.background(!!this.game, this.preferences.musicVolume);
    if (this.view) {
      if (suspended) this.view.stopScrolling();
      this.view.effects.suspended = suspended;
      this.view.node.toggleAttribute("data-apps", this.overlay instanceof AppDrawer);
      this.view.node.style.willChange = suspended && !this.game ? "transform" : "";
      if (!suspended) {
        this.view.node.removeAttribute("data-blur");
        this.view.node.removeAttribute("data-lift");
      }
      for (const video of this.view.node.querySelectorAll("video")) {
        if (suspended) video.pause();
        else void video.play().catch(() => {});
      }
    }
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
