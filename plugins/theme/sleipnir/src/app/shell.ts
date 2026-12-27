import type { InputAction } from "@polymer-fe/frontend/navigation";
import { platformArtwork } from "@polymer-fe/theme-shell/artwork";
import { ThemeShell, type SelectedGame } from "@polymer-fe/theme-shell/shell";
import { ThemeStorage, type InstalledTheme } from "@polymer-fe/theme-shell/themes";
import { Keys, KEYS } from "../input/keys";
import { PegasusApi } from "../pegasus/api";
import { PegasusRuntime } from "../pegasus/runtime";
import { Preferences } from "./preferences";
import { SleipnirScreen } from "./screen";

const ACTIONS: Readonly<Record<string, number>> = {
  activate: KEYS.Return, back: KEYS.Escape, details: KEYS.I, option: KEYS.F, previous: KEYS.Q, next: KEYS.E,
  left: KEYS.Left, right: KEYS.Right, up: KEYS.Up, down: KEYS.Down,
};

/** Runs the selected Pegasus theme inside the shared game shell. */
export class Shell extends ThemeShell<SleipnirScreen, PegasusRuntime> {
  private api: PegasusApi | null = null;

  constructor(host: HTMLElement) {
    super(host, new SleipnirScreen(), new ThemeStorage({
      owner: "sleipnir", index: ".sleipnir-index.json", artwork: platformArtwork,
      preload: [".qml", ".js", ".mjs", "qmldir", "theme.cfg", ".json", ".txt"],
    }), new Preferences());
    window.addEventListener("resize", () => this.view?.resize(window.innerWidth, window.innerHeight));
    window.Polymer.library.addEventListener("metadatachange", event => void this.api?.refresh((event as CustomEvent<{ rootBinaryId: string }>).detail.rootBinaryId));
  }

  protected browse() {
    if (!this.storage.current || !this.api) {
      this.replace(null);
      this.notice.textContent = "No Pegasus theme is installed. Press Start or F1 to install one.";
      if (!this.overlay) this.open(this.themesPage());
      return;
    }
    if (this.view) return;
    this.notice.textContent = "";
    const storage = this.storage, runtime = new PegasusRuntime(this.host, { text: path => storage.source(path), url: path => storage.url(path) }, this.api);
    this.replace(runtime);
    try {
      runtime.start();
    } catch (error) {
      console.error("sleipnir: theme failed to load", error);
      this.replace(null);
      this.message("Theme failed to load", error);
    }
  }

  protected input(action: InputAction) {
    const key = ACTIONS[action.type === "move" ? action.direction ?? "" : action.type];
    return key !== undefined && Keys.dispatch(key, "");
  }

  protected suspend() {
    if (this.view) this.view.root.visible = !this.game;
  }

  protected async loaded(theme: InstalledTheme | undefined) {
    this.api = null;
    if (!theme) return;
    const api = new PegasusApi(theme.resourceId, game => void this.launchPath(game.path, String(game.property("title")!.peek())));
    await api.load();
    this.api = api;
  }

  protected themeChanged(theme: InstalledTheme) {
    this.preferences.theme = theme.id;
    void this.preferences.save();
    void this.loaded(theme).then(() => this.browse(), error => this.message("Theme failed to load", error));
  }

  protected async selected(): Promise<SelectedGame | null> {
    return null;
  }

  protected consoleName() {
    return undefined;
  }
}
