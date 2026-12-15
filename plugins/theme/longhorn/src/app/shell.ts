import type { ControllerMapping, LaunchInstance, LaunchRequest, ShaderPresetEntry } from "@polymer-fe/frontend";
import { LibraryAchievements } from "@polymer-fe/frontend/achievements";
import { InputActionSource } from "@polymer-fe/frontend/input-actions";
import { GameLauncher, LAUNCH_BLOCKED_CODES } from "@polymer-fe/frontend/launch";
import { NavigationRouter, type InputAction } from "@polymer-fe/frontend/navigation";
import { PauseRegistry } from "@polymer-fe/frontend/pause";
import { SaveStateSlots } from "@polymer-fe/frontend/save-states";
import { PlatformShaders, type PlatformShader } from "@polymer-fe/frontend/shaders";
import { StartupRequests, type StartupRequest } from "@polymer-fe/frontend/startup";
import { TextInputQueue } from "@polymer-fe/frontend/text-input";
import { Library, type GameData, type Settings, type SystemData } from "../data/library";
import { Capabilities, type Choice, type Selection } from "../esde/theme";
import { EsdeGamelistView, EsdeSystemView, EsdeView } from "../esde/views";
import { AchievementsOverlay } from "../render/achievements";
import { CaptureOverlay, KeyboardOverlay, MenuOverlay, MenuStyle, type MenuEntry, type MenuPage } from "../render/menu";
import { ThemeScreen } from "../render/screen";
import { ThemeFiles, type InstalledTheme } from "../theme/files";
import { ThemeInstaller } from "../theme/installer";
import { GameView, SCREEN_LAYOUTS, type ScreenLayout } from "../views/game";
import { FolderMenu } from "./folders";
import { MappingMenu } from "./mapping";
import { OrderMenu } from "./order";
import { SaveMenu } from "./saves";
import { StorageMenu } from "./storage";
import { GamelistView } from "../views/gamelist";
import { SystemView } from "../views/system";
import type { View } from "../views/view";
import { Preferences } from "./preferences";

const HIDDEN_VIEWS = new Set(["system", "menu", "screen", "splash"]);
const REGIONS = ["eu", "us", "jp", "br"];

export class Shell {
  private screen: ThemeScreen;
  private router = new NavigationRouter();
  private startup = new StartupRequests(window.Polymer.scraping);
  readonly launcher = new GameLauncher(window.Polymer);
  readonly shaders = new PlatformShaders();
  private pauses = new PauseRegistry();
  private textInput = new TextInputQueue();
  private stopTextInput = () => {};
  private preferences = new Preferences();
  private themes: InstalledTheme[] = [];
  private settings!: Settings;
  private systems: SystemData[] = [];
  private view: View | EsdeView | null = null;
  private game: GameView | null = null;
  private overlay: MenuOverlay | KeyboardOverlay | AchievementsOverlay | null = null;
  private achievements = new LibraryAchievements(window.Polymer);
  private systemCursor = 0;
  private system: SystemData | null = null;
  private presets: Promise<ShaderPresetEntry[]> | null = null;
  style!: MenuStyle;
  private notice = document.createElement("div");
  private resizing = 0;
  private refreshing = 0;

  constructor(private host: HTMLElement) {
    this.screen = new ThemeScreen(host);
    this.notice.style.cssText = "position:absolute;inset:0;display:flex;align-items:center;justify-content:center;color:#ccc;font-size:24px";
    host.appendChild(this.notice);
    this.router.register({ root: document.body, handle: action => this.handle(action) });
    new InputActionSource(window.Polymer, this.router).start();
    window.addEventListener("keydown", event => {
      if (event.key === "F1" && !event.repeat) this.router.dispatch({ type: "pause", origin: "keyboard", sourceId: null, event });
    });
    this.textInput.addEventListener("change", () => this.textRequested());
    window.addEventListener("resize", () => {
      clearTimeout(this.resizing);
      this.resizing = setTimeout(() => { if (this.settings && this.screen.resize()) this.reload(); }, 150);
    });
    window.Polymer.library.addEventListener("metadatachange", event => void this.metadataChanged((event as CustomEvent<{ rootBinaryId: string; keys: readonly string[] }>).detail));
    window.Polymer.library.addEventListener("contentchange", () => {
      clearTimeout(this.refreshing);
      this.refreshing = setTimeout(() => { if (this.settings) void this.refreshSystems(); }, 500);
    });
  }

  private async refreshSystems() {
    const current = this.system ?? this.systems[this.systemCursorView?.cursor ?? this.systemCursor];
    this.systems = await Library.systems(this.settings);
    this.systemCursor = Math.max(0, this.systems.findIndex(system => system.platform === current?.platform));
    const system = this.system && this.systems.find(item => item.platform === this.system?.platform);
    if (system) this.system = system;
    if (this.game || !ThemeFiles.current) return;
    if (system && (this.view instanceof GamelistView || this.view instanceof EsdeGamelistView)) this.showGames(system, this.view.cursor);
    else if (!system) this.showSystems();
  }

  private async metadataChanged({ rootBinaryId, keys }: { rootBinaryId: string; keys: readonly string[] }) {
    const games = await Promise.all(this.systems.map(system => system.changed(rootBinaryId, keys)));
    this.view?.refreshed(games.find(Boolean) ?? null);
  }

  async start() {
    await this.preferences.load();
    this.screen.volume = this.preferences.volume;
    this.settings = {
      root: ThemeFiles.root, subsets: this.preferences.subsets, language: "en", region: this.preferences.region,
      arch: "x86_64", helpPrompts: true, screen: { width: this.screen.width, height: this.screen.height }, esde: {},
    };
    this.style = new MenuStyle(this.screen);
    this.themes = await ThemeFiles.installed();
    if (!this.themes.length) {
      await new ThemeInstaller(text => { this.notice.textContent = text; }).bundled("linear-es-de").catch(error => console.warn("longhorn: bundled theme", error));
      this.notice.textContent = "";
      this.themes = await ThemeFiles.installed();
    }
    const selected = this.themes.find(item => item.id === this.preferences.theme) ?? this.themes[0];
    if (selected) await ThemeFiles.load(selected);
    this.settings.esde = this.preferences.selection(selected?.id ?? "");
    this.systems = await Library.systems(this.settings);
    this.style = this.menuStyle();
    const active = window.Polymer.emulator.activeLaunch;
    if (active) this.resume(active);
    else this.showSystems();
    this.startup.accept(request => this.startupRequest(request));
  }

  private startupRequest(request: StartupRequest) {
    if (request.kind === "scrape") void window.Polymer.library.import({ path: request.path }).catch(error => this.message("Import failed", error));
    else if (request.kind === "package") void this.launchPath(request.path, request.path, request.emulator);
    else this.play(request.options, "", request.options.machine);
  }

  private menuStyle() {
    const style = ThemeFiles.current && !ThemeFiles.esde ? new MenuStyle(this.screen, this.systems[0]?.theme()) : new MenuStyle(this.screen);
    window.Polymer.chrome.setStyle(style.chrome()).catch(error => console.warn("longhorn: chrome style", error));
    return style;
  }

  private get systemCursorView() {
    return this.view instanceof SystemView || this.view instanceof EsdeSystemView ? this.view : null;
  }

  private replace(view: View | EsdeView | null) {
    this.view?.dispose();
    this.view = view;
    if (this.overlay) this.screen.root.appendChild(this.overlay.node);
    this.syncVideos();
  }

  private syncVideos() {
    if (this.view instanceof EsdeView) this.view.suspend(!!this.game || !!this.overlay);
  }

  private showSystems() {
    if (!ThemeFiles.current) {
      this.replace(null);
      this.notice.textContent = "No EmulationStation theme is installed. Press Start or F1 to install one.";
      this.open(this.themesPage());
      return;
    }
    this.notice.textContent = this.systems.length ? "" : "Add games to the library to browse them here.";
    if (!this.systems.length) return;
    this.system = null;
    const open = (system: SystemData) => this.showGames(system);
    this.replace(ThemeFiles.esde ? new EsdeSystemView(this.screen, this.screen.root, this.systems, this.systemCursor, open) : new SystemView(this.screen, this.screen.root, this.systems, this.systemCursor, open));
  }

  private showGames(system: SystemData, cursor = 0) {
    if (this.systemCursorView) this.systemCursor = this.systemCursorView.cursor;
    this.system = system;
    const actions = { back: () => { system.filter = ""; this.showSystems(); }, launch: (game: GameData) => void this.launchPath(game.path, game.game.title) };
    this.replace(ThemeFiles.esde ? new EsdeGamelistView(this.screen, this.screen.root, system, cursor, actions) : new GamelistView(this.screen, this.screen.root, system, this.preferences.view, cursor, actions));
  }

  private handle(action: InputAction) {
    if (this.game) {
      if (action.type !== "pause" && !(action.type === "back" && action.origin === "keyboard")) return false;
      void this.gameMenu();
      return true;
    }
    if (action.type === "pause") {
      this.mainMenu();
      return true;
    }
    if (action.type === "details" && this.system) {
      const system = this.system;
      this.overlay = new KeyboardOverlay(this.screen, this.style, this.router, this.screen.root, "Search games", system.filter, null, (result, text) => {
        this.overlay = null;
        if (result === "submit") { system.filter = text.trim(); this.showGames(system); }
        else this.syncVideos();
      });
      this.syncVideos();
      return true;
    }
    return this.view?.handle(action.type, action.direction) ?? false;
  }

  private open(page: MenuPage, closed: () => void = () => {}) {
    const overlay = this.overlay = new MenuOverlay(this.screen, this.style, this.router, this.screen.root, page, () => {
      this.overlay = null;
      this.syncVideos();
      closed();
    });
    this.syncVideos();
    return overlay;
  }

  message(title: string, error: unknown) {
    const text = error instanceof Error ? error.message : String(error);
    const box = this.open({ title, text, entries: [{ kind: "action", label: "OK", run: () => box.close() }] });
  }

  private mainMenu() {
    const shell = this, system = this.system;
    const view = this.view instanceof GamelistView || this.view instanceof EsdeGamelistView ? this.view : null;
    let game: GameData | undefined;
    const load = () => void (view && system?.filtered().then(games => {
      game = games[view.cursor];
      if (this.overlay === menu) menu.refresh();
    }).catch(error => console.warn("longhorn: achievements", error)));
    const menu = this.open({
      title: "Main menu",
      get entries(): MenuEntry[] {
        const entries: MenuEntry[] = [
          { kind: "submenu", label: "Themes", open: () => shell.themesPage() },
          { kind: "slider", label: "Interface volume", value: Math.round(shell.screen.volume * 100), min: 0, max: 100, step: 5, format: value => `${value}%`, change: value => { shell.screen.volume = shell.preferences.volume = value / 100; void shell.preferences.save(); } },
        ];
        if (ThemeFiles.current) entries.push({ kind: "submenu", label: "UI settings", open: () => shell.uiSettings() });
        entries.push({ kind: "submenu", label: "Library folders", open: () => new FolderMenu({ refresh: () => shell.overlay instanceof MenuOverlay && shell.overlay.refresh(), failed: (title, error) => shell.message(title, error) }).page() });
        entries.push({ kind: "submenu", label: "Saves", open: () => new SaveMenu({ refresh: () => shell.overlay instanceof MenuOverlay && shell.overlay.refresh(), failed: (title, error) => shell.message(title, error) }).page() });
        entries.push({ kind: "submenu", label: "System storage", open: () => shell.storageMenu().page() });
        entries.push({ kind: "submenu", label: "Controller order", open: () => shell.orderMenu([]) });
        entries.push({ kind: "submenu", label: "Controller mapping", open: () => shell.mappingMenu() });
        entries.push({ kind: "action", label: "Switch Polymer theme", run: () => { shell.overlay?.close(); window.Polymer.plugin.pickTheme().catch(error => shell.message("Switch Polymer theme", error)); } });
        if (game && shell.achievements.signedIn() && game.game.launchables.some(launchable => launchable.retroAchievements?.gameId)) {
          const path = game.path;
          entries.push({ kind: "action", label: "Achievements", run: () => {
            menu.close();
            void shell.achievements.load(path).then(set => {
              if (!set) return shell.message("Achievements", new Error("RetroAchievements has no set for this game"));
              shell.overlay = new AchievementsOverlay(shell.screen, shell.style, shell.router, shell.screen.root, shell.achievements, path, set, () => { shell.overlay = null; shell.syncVideos(); });
              shell.syncVideos();
            });
          } });
        }
        return entries;
      },
    }, this.achievements.onChange(load));
    load();
  }

  private orderMenu(mappings: readonly ControllerMapping[]): MenuPage {
    return new OrderMenu({
      refresh: () => this.overlay instanceof MenuOverlay && this.overlay.refresh(),
      close: () => this.overlay?.close(),
      failed: (title, error) => this.message(title, error),
    }, mappings).page();
  }

  private storageMenu() {
    return new StorageMenu({ refresh: () => this.overlay instanceof MenuOverlay && this.overlay.refresh(), failed: (title, error) => this.message(title, error) });
  }

  private mappingMenu(): MenuPage {
    const system = this.system ?? this.systems[this.systemCursor];
    return new MappingMenu({
      capture: page => new CaptureOverlay(this.screen, this.style, this.router, this.screen.root, page),
      refresh: () => this.overlay instanceof MenuOverlay && this.overlay.refresh(),
      failed: (title, error) => this.message(title, error),
    }, system?.fullName).page();
  }

  private themesPage(): MenuPage {
    const shell = this;
    return {
      title: "Themes",
      get entries(): MenuEntry[] {
        const current = ThemeFiles.current?.id;
        const entries: MenuEntry[] = shell.themes.map(theme => ({ kind: "action", label: theme.id === current ? `${theme.name} (current)` : theme.name, run: () => void shell.useTheme(theme) }));
        entries.push(
          { kind: "action", label: "Install theme from zip", run: () => void shell.install(false) },
          { kind: "action", label: "Install theme from folder", run: () => void shell.install(true) },
        );
        if (shell.themes.length) entries.push({ kind: "submenu", label: "Remove theme", open: () => shell.removePage() });
        return entries;
      },
    };
  }

  private removePage(): MenuPage {
    const shell = this;
    return {
      title: "Remove theme",
      get entries(): MenuEntry[] {
        return shell.themes.map(theme => ({ kind: "action", label: theme.name, run: () => void shell.remove(theme) }));
      },
    };
  }

  private async install(folder: boolean) {
    let source: FileSystemFileHandle | FileSystemDirectoryHandle;
    try {
      source = folder ? await showDirectoryPicker() : (await showOpenFilePicker({ types: [{ description: "Theme archive", accept: { "application/zip": [".zip"] } }] }))[0];
    } catch {
      return;
    }
    this.overlay?.close();
    const progress = this.open({ title: "Installing theme", text: "Reading…", entries: [] });
    const installer = new ThemeInstaller(text => progress.replace({ title: "Installing theme", text, entries: [] }));
    try {
      const theme = source.kind === "directory" ? await installer.folder(source as FileSystemDirectoryHandle) : await installer.zip(source as FileSystemFileHandle);
      this.themes = await ThemeFiles.installed();
      progress.close();
      await this.useTheme(theme);
    } catch (error) {
      progress.close();
      this.message("Install failed", error);
    }
  }

  private async remove(theme: InstalledTheme) {
    await new ThemeInstaller(() => {}).remove(theme).catch(error => this.message("Remove failed", error));
    this.themes = await ThemeFiles.installed();
    if (theme.id === ThemeFiles.current?.id) {
      const next = this.themes[0];
      if (next) await this.useTheme(next);
      else {
        ThemeFiles.unload();
        this.overlay?.close();
        this.showSystems();
      }
    }
    if (this.overlay instanceof MenuOverlay) this.overlay.refresh();
  }

  private async useTheme(theme: InstalledTheme) {
    await ThemeFiles.load(theme);
    this.overlay?.close();
    this.replace(null);
    this.screen.clear(this.notice);
    this.change(() => { this.preferences.theme = theme.id; this.preferences.subsets = {}; this.preferences.view = ""; });
  }

  private uiSettings(): MenuPage {
    const shell = this;
    return { title: "UI settings", get entries() { return shell.uiEntries(); } };
  }

  private esdeEntries(): MenuEntry[] {
    const capabilities = Capabilities.of(ThemeFiles.root);
    const theme = (this.system ?? this.systems[0])?.esde();
    const language = theme?.language || "en_US";
    const selection = this.settings.esde;
    const choice = (label: string, key: keyof Selection, value: string, choices: { value: string; label: string }[]): MenuEntry[] =>
      choices.length ? [{ kind: "choice", label, value, choices, change: next => this.change(() => { selection[key] = next; }) }] : [];
    const labelled = (items: Choice[]) => items.filter(item => item.selectable).map(item => ({ value: item.name, label: Capabilities.label(item, language) }));
    const automatic = (items: string[]) => items.length ? [{ value: "automatic", label: "automatic" }, ...items.map(item => ({ value: item, label: item }))] : [];
    return [
      ...choice("Theme variant", "variant", theme?.variant ?? "", labelled(capabilities.variants)),
      ...choice("Color scheme", "colorScheme", theme?.colorScheme ?? "", labelled(capabilities.colorSchemes)),
      ...choice("Font size", "fontSize", theme?.fontSize ?? "", capabilities.fontSizes.map(size => ({ value: size, label: size }))),
      ...choice("Aspect ratio", "aspectRatio", selection.aspectRatio ?? "automatic", automatic(capabilities.aspectRatios)),
      ...choice("Theme language", "language", selection.language ?? "automatic", automatic(capabilities.languages)),
    ];
  }

  private uiEntries(): MenuEntry[] {
    if (ThemeFiles.esde) return this.esdeEntries();
    const theme = (this.system ?? this.systems[0])?.theme();
    const views = [...(theme?.views ?? new Map()).entries()].filter(([name]) => !HIDDEN_VIEWS.has(name));
    const groups = new Map<string, { title: string; choices: { value: string; label: string }[] }>();
    for (const subset of theme?.subsets ?? []) {
      if (subset.subset === "region") continue;
      const group = groups.get(subset.subset) ?? { title: subset.title, choices: [] };
      group.choices.push({ value: subset.name, label: subset.displayName });
      groups.set(subset.subset, group);
    }
    const entries: MenuEntry[] = [
      { kind: "choice", label: "Gamelist view", value: this.preferences.view || theme?.defaultView || "", choices: views.map(([name, view]) => ({ value: name, label: view.displayName || name })), change: value => this.change(() => { this.preferences.view = value; }) },
      { kind: "choice", label: "Region", value: this.preferences.region, choices: REGIONS.map(region => ({ value: region, label: region })), change: value => this.change(() => { this.preferences.region = value; }) },
      ...[...groups].map(([subset, group]): MenuEntry => ({
        kind: "choice", label: group.title, choices: group.choices,
        value: this.preferences.subsets[subset] || theme?.variables.get(`subset.${subset}`) || group.choices[0]?.value || "",
        change: value => this.change(() => { this.preferences.subsets = { ...this.preferences.subsets, [subset]: value }; }),
      })),
    ];
    return entries;
  }

  private change(update: () => void) {
    update();
    void this.preferences.save();
    this.reload();
  }

  private reload() {
    const screen = { width: this.screen.width, height: this.screen.height };
    Object.assign(this.settings, { root: ThemeFiles.root, subsets: this.preferences.subsets, region: this.preferences.region, screen, esde: this.preferences.selection(ThemeFiles.current?.id ?? "") });
    this.systems.forEach(system => system.reset());
    this.style = this.menuStyle();
    if (this.system && (this.view instanceof GamelistView || this.view instanceof EsdeGamelistView)) this.showGames(this.system, this.view.cursor);
    else {
      if (this.systemCursorView) this.systemCursor = this.systemCursorView.cursor;
      this.showSystems();
    }
    if (this.overlay instanceof MenuOverlay) this.overlay.refresh();
  }

  private async launchPath(path: string, title: string, emulator?: string) {
    if (window.Polymer.emulator.activeLaunch) return this.message("Game running", "Close the running game before starting another one.");
    let platform = "";
    try {
      const { launchableId, draft } = await this.launcher.resolve(path, emulator);
      platform = draft.platform;
      this.play(await this.launcher.launch(launchableId, draft), title || draft.name, draft.platform);
    } catch (error) {
      const code = (error as { code?: string })?.code ?? "";
      if (!platform || !LAUNCH_BLOCKED_CODES.includes(code)) return this.message(LAUNCH_BLOCKED_CODES.includes(code) ? "Missing system files" : "Launch failed", error);
      const box = this.open({ title: "Missing system files", text: error instanceof Error ? error.message : String(error), entries: [
        { kind: "submenu", label: "System storage", open: () => this.storageMenu().page(platform) },
        { kind: "action", label: "OK", run: () => box.close() },
      ] });
    }
  }

  private play(request: LaunchRequest, title: string, platform: string) {
    this.game = new GameView(this, this.host, title, platform, this.preferences.screens);
    this.syncVideos();
    void this.game.launch(request);
  }

  private resume(instance: LaunchInstance) {
    this.game = new GameView(this, this.host, "", instance.request.machine, this.preferences.screens);
    this.syncVideos();
    this.game.attach(instance);
  }

  started(instance: LaunchInstance) {
    this.stopTextInput = this.textInput.watch(instance);
  }

  finished(error?: string) {
    this.stopTextInput();
    this.game?.dispose();
    this.game = null;
    this.overlay?.close();
    this.syncVideos();
    if (!this.view) this.showSystems();
    if (error) this.message("Game error", error);
  }

  private async gameMenu() {
    const game = this.game, launch = game?.instance;
    if (!game || !launch || this.overlay) return;
    const release = this.pauses.acquire(launch);
    const platform = launch.request.machine ?? game.platform;
    const [presets, initial] = await Promise.all([this.presets ??= window.Polymer.shaders.list(), this.shaders.setting(platform)]);
    if (this.overlay || this.game !== game) {
      void release();
      return;
    }
    let shader = initial;
    const store = launch.saveStates;
    const close = () => this.overlay?.close();
    const refresh = (setting: Promise<PlatformShader>) => void setting.then(value => { shader = value; this.overlay instanceof MenuOverlay && this.overlay.refresh(); }, error => this.message("Shader failed", error));
    const slots = (load: boolean): MenuPage => ({
      title: load ? "Load state" : "Save state",
      entries: store ? SaveStateSlots.slots(store).filter(({ entry }) => !load || entry).map(({ slot, entry }) => ({
        kind: "action", label: `Slot ${slot + 1}${entry ? ` - ${entry.createdAt.toLocaleString()}` : ""}`,
        run: () => {
          close();
          void (load ? store.restore(slot) : SaveStateSlots.save(store, slot)).catch(error => this.message("Save state failed", error));
        },
      })) : [],
    });
    const categories = [...new Set(presets.map(entry => entry.category))].sort();
    const shaders = (): MenuPage => ({
      title: "Shader",
      get entries(): MenuEntry[] {
        const name = shader.preset?.split("/").pop()?.replace(/\.slangp$/i, "") ?? "None";
        return [
          { kind: "choice", label: `Shader (${name})`, value: shader.enabled && shader.preset ? "on" : "off", choices: [{ value: "on", label: "On" }, { value: "off", label: "Off" }], change: value => shader.preset && refresh(shell.shaders.setEnabled(value === "on")) },
          { kind: "action", label: "No shader", run: () => refresh(shell.shaders.clear()) },
          ...categories.map((category): MenuEntry => ({
            kind: "submenu", label: category || "Presets",
            open: () => ({ title: category || "Presets", entries: presets.filter(entry => entry.category === category).map((entry): MenuEntry => ({ kind: "action", label: entry.name, run: () => refresh(shell.shaders.apply(entry)) })) }),
          })),
        ];
      },
    });
    const shell = this;
    const page: MenuPage = {
      title: "Game options",
      get entries(): MenuEntry[] {
        const entries: MenuEntry[] = [{ kind: "action", label: "Resume game", run: close }];
        if (launch.audio.available) entries.push({ kind: "slider", label: "Volume", value: Math.round(launch.audio.volume * 100), min: 0, max: 100, step: 5, format: value => `${value}%`, change: value => { launch.setVolume(value / 100); shell.overlay instanceof MenuOverlay && shell.overlay.refresh(); } });
        if (game.dual) entries.push({ kind: "choice", label: "Screen layout", value: game.screenLayout, choices: Object.entries(SCREEN_LAYOUTS).map(([value, label]) => ({ value, label })), change: value => { game.screenLayout = shell.preferences.screens = value as ScreenLayout; void shell.preferences.save(); } });
        if (store) entries.push({ kind: "submenu", label: "Save state", open: () => slots(false) }, { kind: "submenu", label: "Load state", open: () => slots(true) });
        entries.push({ kind: "submenu", label: "Controller order", open: () => shell.orderMenu(launch.request.controllerTopology.mappings) });
        entries.push({ kind: "submenu", label: "Shader", open: shaders });
        if (launch.resumable) entries.push({ kind: "action", label: "Suspend game", run: () => { close(); shell.quit(launch, true); } });
        entries.push({ kind: "action", label: "Quit game", run: () => { close(); shell.quit(launch); } });
        return entries;
      },
    };
    this.open(page, () => void release());
  }

  private quit(launch: LaunchInstance, resumable = false) {
    this.shaders.stop();
    launch.close({ resumable });
  }

  private textRequested() {
    const request = this.textInput.current;
    if (!request) return;
    if (request.kind === "keyboard") {
      this.overlay = new KeyboardOverlay(this.screen, this.style, this.router, this.screen.root, request.title || "Enter text", request.initialText ?? "", request.maxLength ?? null,
        (result, text) => { this.overlay = null; this.syncVideos(); this.textInput.finish(result, text, true); });
      this.syncVideos();
      return;
    }
    const box = this.open({
      title: request.title || "Message", text: request.text,
      entries: request.buttons.map((button, index) => ({ kind: "action", label: button.label, run: () => { box.close(); this.textInput.answer({ button: index }, true); } })),
    });
  }
}
