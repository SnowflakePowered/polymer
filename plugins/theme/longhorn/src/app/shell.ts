import type { InputAction } from "@polymer-fe/frontend/navigation";
import { MenuStyle, type MenuEntry, type MenuPage } from "@polymer-fe/theme-shell/menu";
import { ThemeShell } from "@polymer-fe/theme-shell/shell";
import type { InstalledTheme } from "@polymer-fe/theme-shell/themes";
import { Library, type GameData, type Settings, type SystemData } from "../data/library";
import { Capabilities, type Choice, type Selection } from "../esde/theme";
import { EsdeGamelistView, EsdeSystemView, EsdeView } from "../esde/views";
import { MenuTheme } from "../render/menu";
import { GlobalBinding } from "../render/binding";
import { ThemeScreen } from "../render/screen";
import { ThemeFiles } from "../theme/files";
import { GamelistView } from "../views/gamelist";
import { SystemView } from "../views/system";
import type { View } from "../views/view";
import { Preferences } from "./preferences";

const HIDDEN_VIEWS = new Set(["system", "menu", "screen", "splash"]);
const REGIONS = ["eu", "us", "jp", "br"];

export class Shell extends ThemeShell<ThemeScreen, View | EsdeView> {
  declare protected preferences: Preferences;
  private settings!: Settings;
  private systems: SystemData[] = [];
  private systemCursor = 0;
  private system: SystemData | null = null;
  private resizing = 0;
  private refreshing = 0;

  constructor(host: HTMLElement) {
    super(host, new ThemeScreen(host), ThemeFiles, new Preferences());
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
    if (system && this.gamelistView) this.showGames(system, this.gamelistView.cursor);
    else if (!system) this.browse();
  }

  private async metadataChanged({ rootBinaryId, keys }: { rootBinaryId: string; keys: readonly string[] }) {
    const games = await Promise.all(this.systems.map(system => system.changed(rootBinaryId, keys)));
    this.view?.refreshed(games.find(Boolean) ?? null);
  }

  protected installDefault() {
    return window.Polymer.plugin.packages.import("longhorn", { bundled: "dist/esde/linear-es-de" });
  }

  protected async loaded(theme: InstalledTheme | undefined) {
    this.settings = {
      root: ThemeFiles.root, subsets: this.preferences.subsets, language: "en", region: this.preferences.region,
      arch: GlobalBinding.architecture, helpPrompts: true, screen: { width: this.screen.width, height: this.screen.height }, esde: this.preferences.selection(theme?.id ?? ""),
    };
    this.systems = await Library.systems(this.settings);
    this.style = this.menuStyle();
  }

  private menuStyle() {
    const style = new MenuStyle(this.screen, ThemeFiles.current && !ThemeFiles.esde ? MenuTheme.look(this.screen, this.systems[0]?.theme()) : {});
    window.Polymer.chrome.setStyle(style.chrome()).catch(error => console.warn("longhorn: chrome style", error));
    return style;
  }

  private get systemCursorView() {
    return this.view instanceof SystemView || this.view instanceof EsdeSystemView ? this.view : null;
  }

  private get gamelistView() {
    return this.view instanceof GamelistView || this.view instanceof EsdeGamelistView ? this.view : null;
  }

  protected suspend(suspended: boolean) {
    this.view?.suspend(suspended);
  }

  protected browse() {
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
    const actions = { back: () => { system.filter = ""; this.browse(); }, launch: (game: GameData) => void this.launchPath(game.path, game.game.title) };
    this.replace(ThemeFiles.esde ? new EsdeGamelistView(this.screen, this.screen.root, system, cursor, actions) : new GamelistView(this.screen, this.screen.root, system, this.preferences.view, cursor, actions));
  }

  protected input(action: InputAction) {
    if (action.type === "details" && this.system) {
      const system = this.system;
      this.keyboard("Search games", system.filter, null, (result, text) => {
        if (result === "submit") { system.filter = text.trim(); this.showGames(system); }
      });
      return true;
    }
    return this.view?.handle(action.type, action.direction) ?? false;
  }

  protected async selected() {
    const view = this.gamelistView;
    if (!view || !this.system) return null;
    return (await this.system.filtered())[view.cursor] ?? null;
  }

  protected consoleName() {
    return (this.system ?? this.systems[this.systemCursor])?.fullName;
  }

  protected menuEntries(): MenuEntry[] {
    return ThemeFiles.current ? [{ kind: "submenu", label: "UI settings", open: () => this.uiSettings() }] : [];
  }

  protected themeChanged(theme: InstalledTheme) {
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
      ...choice("List selection contrast", "selectionContrast", selection.selectionContrast ?? "theme", [{ value: "theme", label: "Theme default" }, { value: "enhanced", label: "Enhanced" }]),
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
    if (this.system && this.gamelistView) this.showGames(this.system, this.gamelistView.cursor);
    else {
      if (this.systemCursorView) this.systemCursor = this.systemCursorView.cursor;
      this.browse();
    }
    this.refresh();
  }
}
