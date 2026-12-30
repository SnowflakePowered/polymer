import type { AchievementUnlock, ControllerMapping, LaunchInstance, LaunchRequest, LibraryGame, ShaderPresetEntry } from "@polymer-fe/frontend";
import { LibraryAchievements } from "@polymer-fe/frontend/achievements";
import { errorMessage } from "@polymer-fe/frontend/format";
import { InputActionSource } from "@polymer-fe/frontend/input-actions";
import { GameLauncher, LaunchCancelled, type LaunchDownload, type LaunchIssueKind } from "@polymer-fe/frontend/launch";
import { NavigationRouter, type InputAction } from "@polymer-fe/frontend/navigation";
import { PauseRegistry } from "@polymer-fe/frontend/pause";
import { SaveLibrary } from "@polymer-fe/frontend/saves";
import { SaveStateSlots } from "@polymer-fe/frontend/save-states";
import { PlatformShaders, type PlatformShader } from "@polymer-fe/frontend/shaders";
import { StartupRequests, type StartupRequest } from "@polymer-fe/frontend/startup";
import { TextInputQueue } from "@polymer-fe/frontend/text-input";
import { android, systemKeyboard, setSystemKeyboard } from "@polymer-fe/frontend/platform";
import { AchievementsOverlay } from "./achievements";
import { FolderMenu } from "./folders";
import { DownloadOverlay, type GameCover, GameView, type ScreenLayout, type ScreenPreferences } from "./game";
import { FirmwareMenu } from "./firmware";
import { MappingMenu, type MappingHost } from "./mapping";
import { CaptureOverlay, KeyboardOverlay, MenuOverlay, MenuStyle, type MenuEntry, type MenuPage, type Overlay, type ShellScreen } from "./menu";
import { OrderMenu } from "./order";
import { SaveMenu } from "./saves";
import { StorageMenu } from "./storage";
import type { InstalledTheme, ThemeStorage } from "./themes";

export interface ShellPreferences extends ScreenPreferences {
  theme: string;
  volume: number;
  saveProfiles?: Readonly<Record<string, string>>;
  load(): Promise<void>;
  save(): Promise<void>;
}

export type ShellView = Readonly<{ dispose(): void }>;
export type SelectedGame = Readonly<{ path: string; game: LibraryGame }>;

/** The game shell around a theme's own browse views: menus, overlays, theme sets and running games. */
export abstract class ThemeShell<S extends ShellScreen = ShellScreen, V extends ShellView = ShellView> {
  protected router = new NavigationRouter();
  private startup = new StartupRequests(window.Polymer.scraping);
  readonly launcher = new GameLauncher(window.Polymer, progress => this.showLaunchDownload(progress), prompt => {
    if (!prompt) return;
    this.overlay?.close();
    const release = this.game?.instance && this.pauses.acquire(this.game.instance);
    let approved = false;
    const box = this.open({ title: prompt.title, text: prompt.description, entries: [
      { kind: "action", label: "Cancel", run: () => box.close() },
      { kind: "action", label: prompt.confirm, run: () => { approved = true; box.close(); } },
    ] }, () => {
      prompt.answer(approved);
      void release?.().catch(error => console.error("Failed to resume emulator", error));
    });
  });
  private downloadOverlay?: DownloadOverlay;
  private launching = false;
  readonly shaders = new PlatformShaders();
  private pauses = new PauseRegistry();
  private textInput = new TextInputQueue();
  private displayedRequest?: number;
  private stopTextInput = () => {};
  protected useSystemKeyboard = android;
  protected themes: InstalledTheme[] = [];
  protected view: V | null = null;
  protected game: GameView | null = null;
  protected overlay: Overlay | null = null;
  protected achievements = new LibraryAchievements(window.Polymer);
  private presets: Promise<ShaderPresetEntry[]> | null = null;
  style: MenuStyle;
  protected notice = document.createElement("div");

  constructor(protected host: HTMLElement, protected screen: S, protected storage: ThemeStorage, protected preferences: ShellPreferences) {
    this.style = new MenuStyle(screen);
    this.notice.style.cssText = "position:absolute;inset:0;display:flex;align-items:center;justify-content:center;color:#ccc;font-size:24px";
    host.appendChild(this.notice);
    this.router.register({ root: document.body, navigation: true, handle: action => this.handle(action) });
    new InputActionSource(window.Polymer, this.router).start();
    window.addEventListener("keydown", event => {
      if (event.key === "F1" && !event.repeat) this.router.dispatch({ type: "pause", origin: "keyboard", sourceId: null, event });
    });
    this.textInput.addEventListener("change", () => this.textRequested());
  }

  protected launchCover?(title: string): GameCover;
  protected abstract browse(): void;
  protected abstract input(action: InputAction): boolean;
  protected abstract suspend(suspended: boolean): void;
  protected abstract loaded(theme: InstalledTheme | undefined): Promise<void>;
  protected abstract themeChanged(theme: InstalledTheme): void;
  protected abstract selected(): Promise<SelectedGame | null>;
  protected abstract consoleName(): string | undefined;

  protected menuEntries(): MenuEntry[] {
    return [];
  }

  protected mainEntries(appearance: MenuEntry, volume: MenuEntry, system: MenuEntry[], _title?: string): MenuEntry[] {
    return [appearance, volume, ...this.menuEntries(), ...system];
  }

  protected gameMenuEntries(resume: MenuEntry, options: () => MenuEntry[], shader: MenuEntry, quit: MenuEntry, suspend?: MenuEntry): MenuEntry[] {
    return [resume, ...options(), shader, ...(suspend ? [suspend] : []), quit];
  }

  protected installDefault(): Promise<unknown> {
    return Promise.resolve();
  }

  async start() {
    await this.preferences.load();
    this.useSystemKeyboard = await systemKeyboard();
    this.screen.volume = this.preferences.volume;
    this.themes = await this.storage.installed();
    if (!this.themes.length) {
      await this.installDefault().catch(error => console.warn("shell: bundled theme", error));
      this.notice.textContent = "";
      this.themes = await this.storage.installed();
    }
    const selected = this.themes.find(item => item.id === this.preferences.theme) ?? (this.storage.format.builtIn ? undefined : this.themes[0]);
    if (selected) await this.storage.load(selected);
    await this.loaded(selected);
    const active = window.Polymer.emulator.activeLaunch;
    if (active) this.resume(active);
    else this.browse();
    this.startup.accept(request => this.startupRequest(request));
  }

  private startupRequest(request: StartupRequest) {
    if (request.kind === "scrape") void window.Polymer.library.import({ path: request.path }).catch(error => this.message("Import failed", error));
    else if (request.kind === "package") void this.launchPath(request.path, request.path, request.emulator);
    else this.play(request.options, "");
  }

  protected replace(view: V | null) {
    this.view?.dispose();
    this.view = view;
    if (this.overlay) this.host.appendChild(this.overlay.node);
    this.syncMedia();
  }

  protected syncMedia() {
    this.suspend(!!this.game || !!this.overlay || this.launching && !!this.launchCover);
  }

  private handle(action: InputAction) {
    if (this.launching && this.launchCover) return true;
    if (this.game) {
      if (action.type !== "pause" && !(action.type === "back" && action.origin === "keyboard")) return false;
      this.gameMenu();
      return true;
    }
    if (action.type === "pause" || action.type === "confirm") {
      this.mainMenu();
      return true;
    }
    return this.input(action);
  }

  protected open(page: MenuPage, closed: () => void = () => {}) {
    const overlay = this.overlay = new MenuOverlay(this.screen, this.style, this.router, this.host, page, () => {
      this.overlay = null;
      this.syncMedia();
      closed();
    });
    this.syncMedia();
    return overlay;
  }

  protected keyboard(title: string, text: string, maxLength: number | null, finish: (result: "submit" | "cancel", text: string) => void) {
    this.overlay = new KeyboardOverlay(this.screen, this.style, this.router, this.host, title, text, maxLength, this.useSystemKeyboard, (result, value) => {
      this.overlay = null;
      this.syncMedia();
      finish(result, value);
    });
    this.syncMedia();
  }

  protected refresh() {
    if (this.overlay instanceof MenuOverlay) this.overlay.refresh(this.style);
  }

  protected libraryFolders() {
    return new FolderMenu({
      refresh: () => this.refresh(),
      failed: (title, error) => this.message(title, error),
    }).page();
  }

  message(title: string, error: unknown) {
    const text = errorMessage(error);
    const box = this.open({ title, text, entries: [{ kind: "action", label: "OK", run: () => box.close() }] });
  }

  protected mainMenu(title = "Main menu", initial = 0) {
    const shell = this;
    let game: SelectedGame | null = null;
    const load = () => void this.selected().then(selected => {
      game = selected;
      if (this.overlay === menu) menu.refresh();
    }).catch(error => console.warn("shell: achievements", error));
    this.screen.feedback?.("menu");
    const menu = this.open({
      title, initial,
      get entries(): MenuEntry[] {
        const failed = (title: string, error: unknown) => shell.message(title, error);
        const entries = shell.mainEntries(
          { kind: "submenu", label: "Appearance", open: () => shell.appearancePage() },
          { kind: "slider", label: "Interface volume", value: Math.round(shell.screen.volume * 100), min: 0, max: 100, step: 5, format: value => `${value}%`, change: value => { shell.screen.volume = shell.preferences.volume = value / 100; void shell.preferences.save(); } },
          [
            { kind: "submenu", label: "Library folders", open: () => shell.libraryFolders() },
            { kind: "submenu", label: "Firmware and keys", open: () => new FirmwareMenu({ refresh: () => shell.refresh(), failed }).page() },
            ...shell.dataManagementEntries(),
            { kind: "submenu", label: "Controller order", open: () => shell.orderMenu([]) },
            { kind: "submenu", label: "Controller mapping", open: () => shell.mappingMenu() },
            { kind: "submenu", label: "Plugins", open: () => ({
              title: "Plugins",
              entries: [
                { kind: "action", label: "Manage plugins", run: () => void shell.managePlugins() },
              ],
            }) },
          ], title,
        );
        if (game && shell.achievements.signedIn() && game.game.launchables.some(launchable => launchable.retroAchievements?.gameId)) {
          const path = game.path;
          entries.push({ kind: "action", label: "Achievements", run: () => shell.showAchievements(menu, path) });
        }
        return entries;
      },
    }, this.achievements.onChange(load));
    load();
  }

  private appearancePage(): MenuPage {
    const shell = this;
    return {
      title: "Appearance",
      get entries(): MenuEntry[] {
        return [
          { kind: "choice", label: "System keyboard", choices: [{ value: "on", label: "On" }, { value: "off", label: "Off" }], value: shell.useSystemKeyboard ? "on" : "off", change: value => {
            void setSystemKeyboard(value === "on").then(() => { shell.useSystemKeyboard = value === "on"; shell.refresh(); }).catch(error => shell.message("System keyboard", error));
          } },
          { kind: "submenu", label: "Themes", open: () => shell.themesPage() },
          { kind: "action", label: "Switch Polymer theme", run: () => { shell.overlay?.close(); window.Polymer.plugin.pickTheme().catch(error => shell.message("Switch Polymer theme", error)); } },
        ];
      },
    };
  }

  private showAchievements(menu: MenuOverlay, path: string) {
    menu.close();
    void this.achievements.load(path).then(set => {
      if (!set) return this.message("Achievements", new Error("RetroAchievements has no set for this game"));
      this.overlay = new AchievementsOverlay(this.screen, this.style, this.router, this.host, this.achievements, path, set, () => { this.overlay = null; this.syncMedia(); });
      this.syncMedia();
    });
  }

  private orderMenu(mappings: readonly ControllerMapping[]): MenuPage {
    return new OrderMenu({
      refresh: () => this.refresh(),
      close: () => this.overlay?.close(),
      failed: (title, error) => this.message(title, error),
    }, mappings).page();
  }

  protected dataManagementEntries(): MenuEntry[] {
    return [
      { kind: "submenu", label: "Saves", open: () => new SaveMenu({
        refresh: () => this.refresh(),
        failed: (title, error) => this.message(title, error),
        name: submit => {
          const parent = this.overlay;
          this.keyboard("New profile", "", 32, (result, text) => {
            this.overlay = parent;
            if (result === "submit") submit(text);
          });
        },
      }).page() },
      { kind: "submenu", label: "System storage", open: () => this.storageMenu().page() },
    ];
  }

  private storageMenu() {
    return new StorageMenu({ refresh: () => this.refresh(), failed: (title, error) => this.message(title, error) });
  }

  protected mappingMenu(): MenuPage {
    return this.mappingPage({
      capture: page => new CaptureOverlay(this.screen, this.style, this.router, this.host, page),
      refresh: () => this.refresh(),
      failed: (title, error) => this.message(title, error),
    });
  }

  protected mappingPage(host: MappingHost): MenuPage {
    return new MappingMenu(host, this.consoleName()).page();
  }

  protected themesPage(): MenuPage {
    const shell = this;
    return {
      title: "Themes",
      get entries(): MenuEntry[] {
        const current = shell.storage.current?.id;
        const entries: MenuEntry[] = shell.themes.map(theme => ({ kind: "action", label: theme.id === current ? `${theme.name} (current)` : theme.name, run: () => void shell.useTheme(theme) }));
        const builtIn = shell.storage.format.builtIn;
        if (builtIn) entries.unshift({ kind: "action", label: current ? builtIn : builtIn + " (current)", run: () => {
          shell.storage.unload();
          shell.overlay?.close();
          shell.browse();
          void shell.preferences.save();
        } });
        entries.push(
          { kind: "action", label: "Download themes", run: () => shell.downloadThemes() },
          { kind: "action", label: "Install theme from zip", run: () => void shell.install(false) },
          { kind: "action", label: "Install theme from folder", run: () => void shell.install(true) },
        );
        if (shell.themes.length) entries.push({ kind: "submenu", label: "Remove theme", open: () => shell.removePage() });
        return entries;
      },
    };
  }

  protected downloadThemes() {
    void this.managePlugins(this.storage.format.owner);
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

  private async managePlugins(owner?: string) {
    this.overlay?.close();
    try {
      await window.Polymer.plugin.manage(null, owner);
      this.themes = await this.storage.installed();
      const selected = this.themes.find(theme => theme.id === this.storage.current?.id);
      if (!owner && selected) return;
      if (selected) await this.useTheme(selected);
      else {
        this.storage.unload();
        this.replace(null);
        await this.loaded(undefined);
      }
      this.open(this.themesPage());
    } catch (error) {
      this.message(owner ? "Download themes" : "Manage plugins", error);
    }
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
    try {
      const imported = await window.Polymer.plugin.packages.import(this.storage.format.owner, source);
      this.themes = await this.storage.installed();
      const theme = this.themes.find(item => item.id === imported.id);
      if (!theme) throw new Error("The imported theme could not be found.");
      progress.close();
      await this.useTheme(theme);
    } catch (error) {
      progress.close();
      this.message("Install failed", error);
    }
  }

  private async remove(theme: InstalledTheme) {
    try {
      await window.Polymer.plugin.packages.remove(theme.id);
    } catch (error) {
      this.message("Remove failed", error);
      return;
    }
    this.themes = await this.storage.installed();
    if (theme.id === this.storage.current?.id) {
      const next = this.themes[0];
      if (next) await this.useTheme(next);
      else {
        this.storage.unload();
        this.overlay?.close();
        this.browse();
      }
    }
    this.refresh();
  }

  protected async useTheme(theme: InstalledTheme) {
    await this.storage.load(theme);
    this.overlay?.close();
    this.replace(null);
    this.themeChanged(theme);
  }

  protected showLaunchDownload(progress: LaunchDownload | null) {
    if (progress) {
      this.downloadOverlay ??= new DownloadOverlay(this.screen, this.style, this.router, this.host);
      this.downloadOverlay.update(progress);
    } else {
      this.downloadOverlay?.close();
      this.downloadOverlay = undefined;
    }
  }

  protected async launchPath(path: string, title: string, emulator?: string) {
    if (this.launching) return;
    this.launching = true;
    let platform = "";
    let cover: GameCover | undefined;
    try {
      if (!this.game && this.launchCover) {
        cover = this.launchCover(title);
        this.host.appendChild(cover.node);
        this.syncMedia();
      }
      if (!await this.launcher.confirmLaunch()) return;
      const { launchableId, draft } = await this.launcher.resolve(path, emulator);
      platform = draft.platform;
      const profile = this.preferences.saveProfiles?.[launchableId];
      const storage = await SaveLibrary.launchStorage(platform, profile);
      this.play(await this.launcher.launch(launchableId, draft, storage), title || draft.name, cover);
      cover = undefined;
    } catch (error) {
      if (error instanceof LaunchCancelled) return;
      const blocked = GameLauncher.isBlocked(error);
      if (!platform || !blocked) return this.message(blocked ? "Missing system files" : "Launch failed", error);
      const box = this.open({ title: "Missing system files", text: errorMessage(error), entries: [
        { kind: "submenu", label: "System storage", open: () => this.storageMenu().page(platform) },
        { kind: "action", label: "OK", run: () => box.close() },
      ] });
    } finally {
      this.launching = false;
      if (cover) {
        cover.dispose();
        this.syncMedia();
      }
    }
  }

  private play(request: LaunchRequest, title: string, cover = this.launchCover?.(title)) {
    this.game = new GameView(this, this.host, title, request, this.preferences);
    this.syncMedia();
    void this.game.launch(request, cover);
  }

  private resume(instance: LaunchInstance) {
    this.game = new GameView(this, this.host, "", instance.request, this.preferences);
    this.syncMedia();
    this.game.attach(instance);
  }

  started(instance: LaunchInstance) {
    this.stopTextInput = this.textInput.watch(instance);
  }

  achievement(_unlock: AchievementUnlock) {}

  issue(kind: LaunchIssueKind, message: string) {
    const titles: Record<LaunchIssueKind, string> = {
      quickresume: "Suspend failed",
      pauseresume: "Resume failed",
      controllerchange: "Controller update failed",
    };
    this.message(titles[kind], message || titles[kind]);
  }

  finished(error?: string) {
    this.stopTextInput();
    this.textInput.watch(null);
    this.game?.dispose();
    this.game = null;
    this.overlay?.close();
    this.syncMedia();
    if (!this.view) this.browse();
    if (error) this.message("Game error", error);
  }

  private shaderMenu(platform: string): MenuPage {
    const shell = this;
    let shader: PlatformShader | undefined;
    let presets: ShaderPresetEntry[] = [];
    let categories: string[] = [];
    let closed = false;
    const list = this.presets ??= PlatformShaders.list().catch(error => {
      this.presets = null;
      console.warn("shell: shader list", error);
      return [];
    });
    void Promise.all([list, this.shaders.setting(platform)]).then(([entries, initial]) => {
      if (closed) return;
      presets = entries;
      categories = [...new Set(entries.map(entry => entry.category))].sort();
      shader = initial;
      this.refresh();
    }, error => { if (!closed) this.message("Shader failed", error); });
    const refresh = (setting: Promise<PlatformShader>) => void setting.then(value => { shader = value; this.refresh(); }, error => this.message("Shader failed", error));
    return {
      title: "Shader",
      closed: () => { closed = true; },
      get text() { return shader ? undefined : "Loading shaders…"; },
      get entries(): MenuEntry[] {
        if (!shader) return [];
        const name = PlatformShaders.presetName(shader.preset);
        return [
          { kind: "choice", label: `Shader (${name})`, value: shader.enabled && shader.preset ? "on" : "off", choices: [{ value: "on", label: "On" }, { value: "off", label: "Off" }], change: value => shader?.preset && refresh(shell.shaders.setEnabled(value === "on")) },
          { kind: "submenu", label: "Input resolution", open: () => {
            const choices = shell.shaders.inputChoices(shader!);
            return {
              title: "Input resolution",
              initial: choices.findIndex(item => item.value === PlatformShaders.inputKey(shader?.inputSize)),
              get entries(): MenuEntry[] {
                return shell.shaders.inputChoices(shader!).map(({ value, label }) => ({
                  kind: "action", label: value === PlatformShaders.inputKey(shader?.inputSize) ? `✓ ${label}` : label,
                  run: () => {
                    if (value !== "custom") return refresh(shell.shaders.selectInput(value));
                    const parent = shell.overlay;
                    shell.keyboard("Input resolution (width x height)", "", 12, (result, text) => {
                      shell.overlay = parent;
                      if (result === "submit") refresh(shell.shaders.selectInput(text));
                    });
                  },
                }));
              },
            };
          } },
          { kind: "action", label: "No shader", run: () => refresh(shell.shaders.clear()) },
          ...categories.map((category): MenuEntry => ({
            kind: "submenu", label: category || "Presets",
            open: () => ({ title: category || "Presets", entries: presets.filter(entry => entry.category === category).map((entry): MenuEntry => ({ kind: "action", label: entry.name, run: () => refresh(shell.shaders.apply(entry)) })) }),
          })),
        ];
      },
    };
  }

  private gameMenu() {
    const game = this.game, launch = game?.instance;
    if (!game || !launch || this.overlay) return;
    const release = this.pauses.acquire(launch);
    const platform = launch.request.machine ?? game.platform;
    const store = launch.saveStates;
    const close = () => this.overlay?.close();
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
    const shell = this;
    const options = (): MenuEntry[] => {
      const entries: MenuEntry[] = [];
      if (launch.audio.available) entries.push({ kind: "slider", label: "Volume", value: Math.round(launch.audio.volume * 100), min: 0, max: 100, step: 5, format: value => `${value}%`, change: value => { launch.setVolume(value / 100); shell.refresh(); } });
      if (game.dual) entries.push({
        kind: "choice", label: "Screen layout", value: game.screenLayout,
        choices: Object.entries(game.screenLayouts).map(([value, label]) => ({ value, label })),
        change: value => {
          game.screenLayout = shell.preferences[game.layoutPreference] = value as ScreenLayout;
          void shell.preferences.save();
        },
      });
      if (store) entries.push({ kind: "submenu", label: "Save state", open: () => slots(false) }, { kind: "submenu", label: "Load state", open: () => slots(true) });
      entries.push({ kind: "submenu", label: "Controller order", open: () => shell.orderMenu(launch.request.controllerTopology.mappings) });
      return entries;
    };
    const entries = () => this.gameMenuEntries(
      { kind: "action", label: "Resume game", run: () => { shell.screen.feedback?.("resume"); close(); } },
      options, { kind: "submenu", label: "Shader", open: () => this.shaderMenu(platform) },
      { kind: "action", label: "Quit game", run: () => { close(); shell.quit(launch); } },
      launch.resumable ? { kind: "action", label: "Suspend game", run: () => { close(); shell.quit(launch, true); } } : undefined,
    );
    this.screen.feedback?.("pause");
    this.open({ title: "Game options", get entries() { return entries(); } }, () => void release().catch(error => console.error("Failed to resume emulator", error)));
  }

  private quit(launch: LaunchInstance, resumable = false) {
    this.screen.feedback?.(resumable ? "suspend" : "quit");
    this.shaders.stop();
    launch.close({ resumable });
  }

  private textRequested() {
    const request = this.textInput.current;
    if (request?.id === this.displayedRequest) return;
    this.displayedRequest = request?.id;
    if (!request) return;
    if (request.kind === "keyboard") {
      this.keyboard(request.title || request.text || "Enter text", request.initialText ?? "", request.maxLength ?? null,
        (result, text) => this.textInput.finish(result, text, !this.overlay));
      return;
    }
    const box = this.open({
      title: request.title || "Message", text: request.text,
      entries: request.buttons.map((button, index) => ({ kind: "action", label: button.label, run: () => { box.close(); this.textInput.answer({ button: index }, true); } })),
    });
  }
}
