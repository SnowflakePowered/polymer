import { createContext, createEffect, createSignal, onCleanup, onMount, useContext, type ParentProps } from "solid-js";
import { createStore, produce, reconcile, unwrap } from "solid-js/store";
import { useNavigate } from "@solidjs/router";
import { LibraryState, type LibraryActivity, type LibraryEntry, type LibraryQuery } from "@polymer-fe/frontend/library-state";
import { GameLauncher } from "@polymer-fe/frontend/launch";
import { NotificationCenter, type Notification } from "@polymer-fe/frontend/notifications";
import { StartupRequests, type StartupRequest } from "@polymer-fe/frontend/startup";
import { PauseRegistry } from "@polymer-fe/frontend/pause";
import { PlatformShaders, type PlatformShader } from "@polymer-fe/frontend/shaders";
import type { LaunchInstance, LaunchRequest, PackageConfiguration } from "@polymer-fe/frontend";

const RECENT_KEY = "polymer.glass.recent";
const VIEW_KEY = "polymer.glass.view";
const RECENT_LIMIT = 60;
export const FADE_MS = 280;
export const DUAL_SCREEN_PLATFORMS = ["NINTENDO_3DS", "NINTENDO_N3DS"];
const GAME_WINDOW = "width=960,height=720,titlebar=no";

export type Section = "all" | "favorites" | "recent" | `platform:${string}`;
export type Phase =
  | { kind: "idle" }
  | { kind: "preparing"; name: string; path: string }
  | { kind: "launching"; name: string };
export type Menu = "hud" | "states" | "shader" | "exit" | null;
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
  launchableId: string | null;
  draft: PackageConfiguration | null;
  title: string | null;
  request: LaunchRequest | null;
  launch: LaunchInstance | null;
  closing: string | null;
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

export class Shell {
  readonly state: ShellState;
  private readonly set: (...args: any[]) => void;
  readonly games = new GameLauncher(window.Polymer);
  readonly pauses = new PauseRegistry();
  readonly shaders = new PlatformShaders();
  readonly library: LibraryState;
  readonly notifications: NotificationCenter;
  private preparation: AbortController | null = null;
  private closed: Promise<void> = Promise.resolve();
  private readonly window = createSignal<Window | null>(null);
  readonly gameWindow = this.window[0];

  constructor(readonly navigate: (path: string, replace?: boolean) => void) {
    const [state, set] = createStore<ShellState>({
      phase: { kind: "idle" }, games: [], total: 0, activities: [], platforms: [], section: "all", search: "", mode: "grid", scale: 1, recent: [],
      details: null, settings: false, launchableId: null, draft: null, title: null, request: null, launch: window.Polymer.emulator.activeLaunch, closing: null, cover: false, paused: false,
      audio: { available: false, volume: 1, muted: false }, notifications: {}, menu: null, shader: { preset: null, enabled: true },
    });
    this.state = state;
    this.set = set as (...args: any[]) => void;
    this.library = new LibraryState(window.Polymer.library, window.Polymer.jobs, snapshot => {
      this.set("games", reconcile(snapshot.games, { key: "path" }));
      this.set("total", snapshot.total);
      this.set("activities", reconcile(snapshot.activities, { key: "id" }));
    }, this.fail);
    this.notifications = new NotificationCenter(window.Polymer, items => this.set("notifications", reconcile(Object.fromEntries(items.map(item => [item.id, item])))));
  }

  update(...args: any[]) { this.set(...args); }

  readonly fail = (error: unknown) => {
    this.set("phase", { kind: "idle" });
    this.notifications.upsert({ id: "error", title: "Something went wrong", message: message(error), state: "error" });
  };

  async refreshPlatforms() {
    const platforms = await window.Polymer.library.games.platforms();
    this.set("platforms", [...platforms].sort((a, b) => platformName(a).localeCompare(platformName(b))));
    const section = this.state.section;
    if (section.startsWith("platform:") && !platforms.includes(section.slice(9))) this.choose("all");
  }

  query(): LibraryQuery {
    const { section, search } = this.state;
    const text = search.trim() || undefined;
    if (section === "favorites") return { where: { "user.favorite": true }, sort: "title", text };
    if (section.startsWith("platform:")) return { platforms: [section.slice(9)], sort: "title", text };
    return { sort: "title", text };
  }

  choose(section: Section) {
    this.set("section", section);
    this.library.setQuery(this.query());
  }

  search(text: string) {
    this.set("search", text);
    this.library.setQuery(this.query());
  }

  visible() {
    if (this.state.section !== "recent") return this.state.games;
    const games = new Map(this.state.games.map(game => [game.path, game]));
    return this.state.recent.flatMap(entry => games.get(entry.path) ?? []);
  }

  view(mode: ShellState["mode"], scale: number) {
    this.set(produce((state: ShellState) => { state.mode = mode; state.scale = Math.max(0.6, Math.min(2, Math.round(scale * 10) / 10)); }));
    void Promise.resolve(localStorage.setItem(VIEW_KEY, JSON.stringify({ mode: this.state.mode, scale: this.state.scale }))).catch(() => {});
  }

  lastPlayed(path: string) {
    return this.state.recent.find(entry => entry.path === path)?.playedAt;
  }

  async open(game: Pick<LibraryEntry, "path" | "name" | "emulator">, then: "details" | "launch") {
    await this.closed;
    if (window.Polymer.emulator.activeLaunch) return this.fail(new Error("Close the running game before opening another one"));
    this.preparation?.abort();
    const preparation = this.preparation = new AbortController();
    this.set(produce((state: ShellState) => {
      state.phase = { kind: "preparing", name: game.name, path: game.path };
      state.details = then === "details" ? game.path : null;
      state.launchableId = null;
      state.draft = null;
      state.title = game.name;
    }));
    try {
      const resolved = await this.games.resolve(game.path, game.emulator || undefined, preparation.signal);
      if (preparation.signal.aborted) return;
      this.set(produce((state: ShellState) => { state.launchableId = resolved.launchableId; state.draft = resolved.draft; state.phase = { kind: "idle" }; }));
      if (then === "launch") await this.launch();
    } catch (error) {
      if (preparation.signal.aborted) return;
      this.fail(error);
    }
  }

  async launch() {
    const { launchableId, draft } = this.state;
    if (!launchableId || !draft) return;
    const title = this.state.title ?? draft.name;
    this.set(produce((state: ShellState) => { state.phase = { kind: "launching", name: title }; state.cover = true; }));
    try {
      const request = this.games.launch(launchableId, structuredClone(unwrap(draft)));
      request.catch(() => {});
      await new Promise(resolve => setTimeout(resolve, FADE_MS));
      this.set("details", null);
      this.showGame(title);
      this.set("request", await request);
    } catch (error) {
      this.fail(error);
      this.set("cover", false);
      this.hideGame();
    }
  }

  closeDetails() {
    this.preparation?.abort();
    this.set(produce((state: ShellState) => { state.details = null; state.launchableId = null; state.draft = null; state.phase = { kind: "idle" }; }));
  }

  /** Shows the game in its own window, or in this one where windows cannot open. */
  showGame(title: string) {
    if (this.gameWindow()) return;
    const opened = window.open("", title, GAME_WINDOW);
    if (!opened) return void this.navigate("/game", true);
    this.window[1](() => opened);
    this.set("cover", false);
    opened.addEventListener("unload", () => {
      if (this.gameWindow() !== opened) return;
      this.window[1](null);
      if (this.state.launch) this.exitGame();
      else this.finished();
    });
  }

  private hideGame() {
    const opened = this.gameWindow();
    if (!opened) return void this.navigate("/", true);
    this.window[1](null);
    opened.close();
  }

  started(instance: LaunchInstance) {
    this.set(produce((state: ShellState) => { state.launch = instance; state.phase = { kind: "idle" }; state.cover = false; }));
    const draft = this.state.draft;
    if (!draft) return;
    const entry: LibraryEntry = { path: draft.path, name: draft.name, platform: draft.platform, emulator: draft.selectedEmulator, playedAt: Date.now() };
    this.set("recent", (recent: LibraryEntry[]) => [entry, ...recent.filter(item => item.path !== entry.path)].slice(0, RECENT_LIMIT));
  }

  private reset(state: ShellState) {
    state.request = null; state.launch = null; state.menu = null; state.paused = false; state.phase = { kind: "idle" }; state.cover = false;
  }

  finished(error?: string) {
    this.shaders.stop();
    if (error) this.fail(new Error(error));
    this.set(produce((state: ShellState) => this.reset(state)));
    this.hideGame();
  }

  exitGame() {
    const launch = this.state.launch;
    if (!launch) return;
    const path = this.state.draft?.path ?? null;
    this.shaders.stop();
    this.set(produce((state: ShellState) => { state.closing = path; this.reset(state); }));
    this.hideGame();
    const closed = () => { if (this.state.closing === path) this.set("closing", null); };
    this.closed = launch.closed.then(closed, closed);
    launch.close();
  }

  selectEmulator(value: string) {
    const { draft, launchableId } = this.state;
    if (!draft || !launchableId) return;
    const automatic = value === (draft.candidates.find(item => item.id === draft.platformEmulator)?.id ?? draft.candidates[0]?.id);
    this.set("draft", { gameEmulator: automatic ? null : value, selectedEmulator: value });
    void window.Polymer.configuration.select(launchableId, automatic ? null : value).catch(this.fail);
  }

  setVolume(volume: number) {
    this.set("audio", "volume", volume);
    this.state.launch?.setVolume(volume);
  }

  readonly accept = (request: StartupRequest) => {
    if (request.kind === "scrape") return void this.library.import(request.path);
    if (request.kind === "package") return void this.open({ path: request.path, name: request.path.split(/[\\/]/).pop() ?? request.path, emulator: request.emulator ?? "" }, "launch");
    this.set("request", request.options);
    this.set("phase", { kind: "launching", name: request.options.command });
    this.showGame(request.options.command);
  };

  private players = this.assignedPlayers();

  private assignedPlayers() {
    return new Map(window.Polymer.controllers.players.flatMap(player => player.controller ? [[player.controller.id, player.index] as const] : []));
  }

  readonly playerChanged = () => {
    for (const player of window.Polymer.controllers.players) {
      if (player.controller && this.players.get(player.controller.id) !== player.index) {
        this.notifications.upsert({ id: "controller", title: player.controller.name, message: `Player ${player.index + 1}`, state: "info" });
      }
    }
    this.players = this.assignedPlayers();
  };
}

const ShellContext = createContext<Shell>();

export function ShellProvider(props: ParentProps) {
  const navigate = useNavigate();
  const shell = new Shell((path, replace = false) => navigate(path, { replace }));
  let recentLoaded = false;
  const contentChanged = () => void shell.refreshPlatforms().catch(() => {});
  onMount(() => {
    shell.library.start();
    shell.library.setQuery(shell.query());
    shell.notifications.start();
    contentChanged();
    window.Polymer.library.addEventListener("contentchange", contentChanged);
    void Promise.resolve(localStorage.getItem(RECENT_KEY)).then(stored => {
      const recent = JSON.parse(stored || "[]");
      if (Array.isArray(recent)) shell.update("recent", recent);
    }).catch(() => {}).finally(() => { recentLoaded = true; });
    void Promise.resolve(localStorage.getItem(VIEW_KEY)).then(stored => {
      const view = JSON.parse(stored || "null");
      if (view) shell.view(view.mode === "list" ? "list" : "grid", Number(view.scale) || 1);
    }).catch(() => {});
    window.Polymer.controllers.addEventListener("playerchange", shell.playerChanged);
    if (shell.state.launch) shell.showGame("Polymer");
    onCleanup(startup.accept(shell.accept));
    onCleanup(() => {
      shell.library.dispose();
      shell.notifications.dispose();
      window.Polymer.library.removeEventListener("contentchange", contentChanged);
      window.Polymer.controllers.removeEventListener("playerchange", shell.playerChanged);
    });
  });
  createEffect(() => {
    const recent = JSON.stringify(shell.state.recent);
    if (recentLoaded) void Promise.resolve(localStorage.setItem(RECENT_KEY, recent)).catch(() => {});
  });
  createEffect(() => {
    if (shell.state.games.length < shell.state.total) shell.library.loadMore();
  });
  createEffect(() => {
    for (const activity of shell.state.activities.map(activity => ({ ...activity }))) shell.notifications.upsert({ ...activity, id: `library:${activity.id}` });
  });
  return <ShellContext.Provider value={shell}>{props.children}</ShellContext.Provider>;
}

export function useShell() {
  const shell = useContext(ShellContext);
  if (!shell) throw new Error("Glass shell is unavailable");
  return shell;
}
