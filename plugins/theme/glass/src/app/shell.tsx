import { reconcile, createContext, createTrackedEffect, createSignal, useContext, type ParentProps, snapshot } from "solid-js";
import { useNavigate } from "@solidjs/router";
import type { LibraryActivity, LibraryEntry, LibraryQuery } from "@polymer-fe/frontend/library-state";
import type { Notification } from "@polymer-fe/frontend/notifications";
import { LAUNCH_BLOCKED_CODES } from "@polymer-fe/frontend/launch";
import { StartupRequests, type StartupRequest } from "@polymer-fe/frontend/startup";
import { ShellCore } from "@polymer-fe/solid/shell";
import { PlatformShaders, type PlatformShader } from "@polymer-fe/frontend/shaders";
import type { LaunchInstance, LaunchRequest, PackageConfiguration } from "@polymer-fe/frontend";

const RECENT_KEY = "polymer.glass.recent";
const VIEW_KEY = "polymer.glass.view";
const RECENT_LIMIT = 60;
export const FADE_MS = 280;
const GAME_WINDOW = "width=960,height=720,titlebar=no";
const SETTINGS_WINDOW = "width=900,height=640,titlebar=no";

export type Section = "all" | "favorites" | "recent" | `platform:${string}`;
export type Phase =
  | { kind: "idle" }
  | { kind: "preparing"; name: string; path: string }
  | { kind: "launching"; name: string }
  | { kind: "closing"; name: string; resumable: boolean };
export type Menu = "hud" | "states" | "shader" | "order" | "exit" | null;
export type ShellState = {
  phase: Phase;
  games: LibraryEntry[];
  total: number;
  activities: LibraryActivity[];
  platforms: string[];
  section: Section;
  search: string;
  mode: "grid" | "list";
  scale: number;
  recent: LibraryEntry[];
  details: string | null;
  settings: boolean;
  storage: string | null;
  activity: boolean;
  launchableId: string | null;
  draft: PackageConfiguration | null;
  title: string | null;
  request: LaunchRequest | null;
  launch: LaunchInstance | null;
  cover: boolean;
  paused: boolean;
  audio: { available: boolean; volume: number; muted: boolean };
  notifications: Record<string, Notification>;
  menu: Menu;
  shader: PlatformShader;
};

const startup = new StartupRequests(window.Polymer.scraping);
import.meta.hot?.dispose(() => startup.dispose());

const message = (error: unknown) => error instanceof Error ? error.message : String(error);
export const platformName = (platform: string) => window.Polymer.machine(platform)?.name ?? platform;

export class Shell extends ShellCore<ShellState> {
  readonly shaders = new PlatformShaders();
  private preparation: AbortController | null = null;
  private readonly window = createSignal<Window | null>(null);
  readonly gameWindow = this.window[0];
  private readonly settings = createSignal<Window | null>(null);
  readonly settingsWindow = this.settings[0];

  constructor(readonly navigate: (path: string, replace?: boolean) => void) {
    super({
      phase: { kind: "idle" }, games: [], total: 0, activities: [], platforms: [], section: "all", search: "", mode: "grid", scale: 1, recent: [],
      details: null, settings: false, storage: null, activity: false, launchableId: null, draft: null, title: null, request: null, launch: window.Polymer.emulator.activeLaunch, cover: false, paused: false,
      audio: { available: false, volume: 1, muted: false }, notifications: {}, menu: null, shader: { preset: null, enabled: true },
    }, { key: RECENT_KEY, limit: RECENT_LIMIT });
  }

  async refreshPlatforms() {
    const platforms = await window.Polymer.library.games.platforms();
    this.update(state => { state.platforms = [...platforms].sort((a, b) => platformName(a).localeCompare(platformName(b))); });
    const section = this.state.section;
    if (section.startsWith("platform:") && !platforms.includes(section.slice(9))) this.choose("all");
  }

  query(section = this.state.section, search = this.state.search): LibraryQuery {
    const text = search.trim() || undefined;
    if (section === "favorites") return { where: { "user.favorite": true }, sort: "title", text };
    if (section.startsWith("platform:")) return { platforms: [section.slice(9)], sort: "title", text };
    return { sort: "title", text };
  }

  choose(section: Section) {
    this.update(state => { state.section = section; });
    this.library.setQuery(this.query(section));
  }

  search(text: string) {
    this.update(state => { state.search = text; });
    this.library.setQuery(this.query(this.state.section, text));
  }

  visible() {
    if (this.state.section !== "recent") return this.state.games;
    const games = new Map(this.state.games.map(game => [game.path, game]));
    return this.state.recent.flatMap(entry => games.get(entry.path) ?? []);
  }

  view(mode: ShellState["mode"], scale: number) {
    const view = { mode, scale: Math.max(0.6, Math.min(2, Math.round(scale * 10) / 10)) };
    this.update(state => { Object.assign(state, view); });
    void Promise.resolve(localStorage.setItem(VIEW_KEY, JSON.stringify(view))).catch(() => {});
  }

  lastPlayed(path: string) {
    return this.state.recent.find(entry => entry.path === path)?.playedAt;
  }

  async open(game: Pick<LibraryEntry, "path" | "name" | "emulator">, then: "details" | "launch") {
    if (then === "launch" && !await window.Polymer.emulator.confirmLaunch()) return;
    this.preparation?.abort();
    const preparation = this.preparation = new AbortController();
    this.update(state => {
      state.phase = { kind: "preparing", name: game.name, path: game.path };
      state.details = then === "details" ? game.path : null;
      state.launchableId = null;
      state.draft = null;
      state.title = game.name;
    });
    try {
      const resolved = await this.games.resolve(game.path, game.emulator || undefined, preparation.signal);
      if (preparation.signal.aborted) return;
      this.update(state => { state.launchableId = resolved.launchableId; state.draft = resolved.draft; state.phase = { kind: "idle" }; });
      if (then === "launch") await this.launch(resolved, preparation.signal);
    } catch (error) {
      if (preparation.signal.aborted) return;
      this.fail(error);
    }
  }

  async launch({ launchableId, draft }: Pick<ShellState, "launchableId" | "draft"> = this.state, signal?: AbortSignal) {
    if (!launchableId || !draft) return;
    if (!signal && !await window.Polymer.emulator.confirmLaunch()) return;
    const title = this.state.title ?? draft.name;
    this.update(state => { state.phase = { kind: "launching", name: title }; state.cover = true; });
    try {
      const [request] = await Promise.all([
        this.games.launch(launchableId, structuredClone(snapshot(draft))),
        new Promise(resolve => setTimeout(resolve, FADE_MS)),
      ]);
      if (signal?.aborted) return window.Polymer.emulator.discard(request);
      this.update(state => { state.details = null; });
      this.showGame(title);
      this.update(state => { state.request = request; });
    } catch (error) {
      this.fail(error);
      this.update(state => { state.cover = false; });
      this.hideGame();
      const platform = this.state.draft?.platform;
      if (platform && LAUNCH_BLOCKED_CODES.includes((error as { code?: string })?.code ?? "")) this.update(state => { state.details = null; state.settings = true; state.storage = platform; });
    }
  }

  closeDetails() {
    this.preparation?.abort();
    this.update(state => { state.details = null; state.launchableId = null; state.draft = null; state.phase = { kind: "idle" }; });
  }

  /** Shows the game in its own window, or in this one where windows cannot open. */
  showGame(title: string) {
    if (this.gameWindow()) return;
    const opened = window.open("", title, GAME_WINDOW);
    if (!opened) return void this.navigate("/game", true);
    this.window[1](() => opened);
    this.update(state => { state.cover = false; });
    opened.addEventListener("unload", () => {
      if (this.gameWindow() !== opened) return;
      this.window[1](null);
      if (this.state.launch) this.exitGame();
      else this.finished();
    });
  }

  /** Shows settings in their own window, or in this one where windows cannot open. */
  openSettings() {
    const current = this.settingsWindow();
    if (current) return current.focus();
    const opened = window.open("", "Settings", SETTINGS_WINDOW);
    if (!opened) return this.update(state => { state.settings = true; });
    this.settings[1](() => opened);
    opened.addEventListener("unload", () => { if (this.settingsWindow() === opened) this.settings[1](null); });
  }

  private hideGame() {
    const opened = this.gameWindow();
    if (!opened) return void this.navigate("/", true);
    this.window[1](null);
    queueMicrotask(() => opened.close());
  }

  started(instance: LaunchInstance) {
    this.update(state => { state.launch = instance; state.phase = { kind: "idle" }; state.cover = false; });
    this.remember();
  }

  private reset(state: ShellState) {
    state.request = null; state.launch = null; state.menu = null; state.paused = false; state.phase = { kind: "idle" }; state.cover = false;
  }

  finished(error?: string) {
    this.shaders.stop();
    if (error) this.fail(new Error(error));
    this.update(state => this.reset(state));
    this.hideGame();
  }

  exitGame(resumable = false) {
    const launch = this.state.launch;
    if (!launch) return;
    this.shaders.stop();
    this.update(state => { state.menu = null; state.cover = true; state.phase = { kind: "closing", name: state.draft?.name ?? "", resumable }; });
    launch.close({ resumable });
  }

  emulator() {
    const draft = this.state.draft;
    return draft?.candidates.find(item => item.id === draft.selectedEmulator) ?? draft?.candidates[0];
  }

  configure(group: string, option: string, value: boolean | number | string | null) {
    const { launchableId } = this.state;
    const emulator = this.emulator();
    if (!launchableId || !emulator) return;
    const values = structuredClone(snapshot(emulator.userConfiguration)) as Record<string, Record<string, boolean | number | string | null>>;
    (values[group] ||= {})[option] = value;
    this.editEmulator(emulator.id, candidate => { candidate.userConfiguration = values; });
    void window.Polymer.configuration.configure(launchableId, emulator.id, values).then(result => {
      if (!result || this.state.launchableId !== launchableId) return;
      this.editEmulator(emulator.id, candidate => {
        reconcile(result.configuration, "key")(candidate.configuration);
        reconcile(result.userConfiguration)(candidate.userConfiguration);
      });
    }).catch(this.fail);
  }

  selectEmulator(value: string) {
    const { draft, launchableId } = this.state;
    if (!draft || !launchableId) return;
    const automatic = value === (draft.candidates.find(item => item.id === draft.platformEmulator)?.id ?? draft.candidates[0]?.id);
    this.update(state => { if (state.draft) Object.assign(state.draft, { gameEmulator: automatic ? null : value, selectedEmulator: value }); });
    void window.Polymer.configuration.select(launchableId, automatic ? null : value).catch(this.fail);
  }

  readonly accept = (request: StartupRequest) => {
    if (request.kind === "scrape") return void this.library.import(request.path);
    if (request.kind === "package") return void this.open({ path: request.path, name: request.path.split(/[\\/]/).pop() ?? request.path, emulator: request.emulator ?? "" }, "launch");
    this.update(state => {
      state.request = request.options;
      state.phase = { kind: "launching", name: request.options.command };
    });
    this.showGame(request.options.command);
  };

}

const ShellContext = createContext<Shell>();

export function ShellProvider(props: ParentProps) {
  const navigate = useNavigate();
  const shell = new Shell((path, replace = false) => navigate(path, { replace }));
  const contentChanged = () => void shell.refreshPlatforms().catch(() => {});
  shell.mount(startup, () => {
    shell.library.setQuery(shell.query());
    contentChanged();
    window.Polymer.library.addEventListener("contentchange", contentChanged);
    void Promise.resolve(localStorage.getItem(VIEW_KEY)).then(stored => {
      const view = JSON.parse(stored || "null");
      if (view) shell.view(view.mode === "list" ? "list" : "grid", Number(view.scale) || 1);
    }).catch(() => {});
    if (shell.state.launch) shell.showGame("Polymer");
    return () => window.Polymer.library.removeEventListener("contentchange", contentChanged);
  });
  createTrackedEffect(() => {
    if (shell.state.games.length < shell.state.total) shell.library.loadMore();
  });
  return <ShellContext value={shell}>{props.children}</ShellContext>;
}

export function useShell() {
  const shell = useContext(ShellContext);
  if (!shell) throw new Error("Glass shell is unavailable");
  return shell;
}
