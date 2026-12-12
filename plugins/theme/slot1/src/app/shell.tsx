import { createContext, createEffect, onCleanup, onMount, useContext, type ParentProps } from "solid-js";
import { createStore, produce, reconcile, unwrap } from "solid-js/store";
import { useNavigate } from "@solidjs/router";
import { LibraryState, type LibraryActivity, type LibraryEntry } from "@polymer-fe/frontend/library-state";
import { GameLauncher } from "@polymer-fe/frontend/launch";
import { NotificationCenter, type Notification } from "@polymer-fe/frontend/notifications";
import { StartupRequests, type StartupRequest } from "@polymer-fe/frontend/startup";
import { PauseRegistry } from "@polymer-fe/frontend/pause";
import type { LaunchInstance, LaunchRequest, PackageConfiguration } from "@polymer-fe/frontend";
import { CartStage } from "../ui/cart";

const RECENT_KEY = "polymer.slot1.recent";
const RECENT_LIMIT = 60;

export type Phase =
  | { kind: "idle" }
  | { kind: "preparing"; name: string; path: string; platform: string }
  | { kind: "launching"; name: string };
export const DUAL_SCREEN_PLATFORMS = ["NINTENDO_3DS", "NINTENDO_N3DS"];
export type ShellState = {
  phase: Phase;
  games: LibraryEntry[];
  total: number;
  activities: LibraryActivity[];
  platforms: string[];
  platform: string | null;
  search: string;
  selected: Record<string, number>;
  recent: LibraryEntry[];
  launchableId: string | null;
  draft: PackageConfiguration | null;
  request: LaunchRequest | null;
  launch: LaunchInstance | null;
  closing: string | null;
  inserting: string | null;
  cover: boolean;
  unit: number;
  audio: { available: boolean; volume: number; muted: boolean };
  notifications: Record<string, Notification>;
  menu: "pause" | "states" | "order" | "exit" | null;
};

const startup = new StartupRequests(window.Polymer.scraping);
import.meta.hot?.dispose(() => startup.dispose());

export const WIPE_MS = 300;

const message = (error: unknown) => error instanceof Error ? error.message : String(error);

export const platformName = (platform: string) => window.Polymer.machine(platform)?.name ?? platform;

export class Shell {
  readonly state: ShellState;
  private readonly set: (...args: any[]) => void;
  readonly games = new GameLauncher(window.Polymer);
  readonly pauses = new PauseRegistry();
  readonly library: LibraryState;
  readonly notifications: NotificationCenter;
  private preparation: AbortController | null = null;
  private closed: Promise<void> = Promise.resolve();

  constructor(readonly navigate: (path: string, replace?: boolean) => void) {
    const [state, set] = createStore<ShellState>({
      phase: { kind: "idle" }, games: [], total: 0, activities: [], platforms: [], platform: null, search: "", selected: {}, recent: [],
      launchableId: null, draft: null, request: null, launch: window.Polymer.emulator.activeLaunch, closing: null, inserting: null, cover: false, unit: window.innerHeight / 100,
      audio: { available: false, volume: 1, muted: false }, notifications: {}, menu: null,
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
    this.set("platforms", platforms);
    if (!this.state.platform || !platforms.includes(this.state.platform)) this.choosePlatform(platforms[0] ?? null);
  }

  choosePlatform(platform: string | null) {
    this.set("platform", platform);
    this.library.setQuery({ platforms: platform ? [platform] : [], sort: "title", text: this.state.search });
  }

  search(text: string) {
    this.set("search", text);
    this.choosePlatform(this.state.platform);
  }

  stepPlatform(step: number) {
    const { platforms, platform } = this.state;
    if (platforms.length < 2) return;
    const index = platforms.indexOf(platform ?? "");
    this.choosePlatform(platforms[(index + step + platforms.length) % platforms.length]);
  }

  select(index: number) {
    if (this.state.platform) this.set("selected", this.state.platform, index);
  }

  lastPlayed(path: string) {
    return this.state.recent.find(entry => entry.path === path)?.playedAt;
  }

  async open(game: Pick<LibraryEntry, "path" | "name" | "emulator" | "platform">, then: "inspect" | "launch") {
    await this.closed;
    if (window.Polymer.emulator.activeLaunch) return this.fail(new Error("Close the running game before opening another one"));
    this.preparation?.abort();
    const preparation = this.preparation = new AbortController();
    this.set("phase", { kind: "preparing", name: game.name, path: game.path, platform: game.platform });
    const inserted = then === "launch" ? this.insert(game) : undefined;
    try {
      const resolved = await this.games.resolve(game.path, game.emulator || undefined, preparation.signal);
      if (preparation.signal.aborted) return;
      this.set("launchableId", resolved.launchableId);
      this.set("draft", resolved.draft);
      this.set("phase", { kind: "idle" });
      if (then === "launch") await this.launch(inserted);
      else this.navigate("/inspect");
    } catch (error) {
      if (preparation.signal.aborted) return;
      this.fail(error);
      this.uncover();
    }
  }

  async launch(inserted?: Promise<void>) {
    const { launchableId, draft } = this.state;
    if (!launchableId || !draft) return;
    this.set("phase", { kind: "launching", name: draft.name });
    try {
      const request = this.games.launch(launchableId, structuredClone(unwrap(draft)));
      request.catch(() => {});
      await inserted;
      this.set("cover", true);
      await new Promise(resolve => setTimeout(resolve, WIPE_MS));
      this.navigate("/game", true);
      this.set("request", await request);
    } catch (error) {
      this.fail(error);
      this.uncover();
    }
  }

  private insert(game: Pick<LibraryEntry, "path" | "platform">) {
    this.set("inserting", game.path);
    return new Promise<void>(resolve => setTimeout(resolve, CartStage.insertDuration(game.platform) * 1000));
  }

  private uncover() {
    this.set(produce((state: ShellState) => { state.inserting = null; state.cover = false; }));
    this.navigate("/", true);
  }

  started(instance: LaunchInstance) {
    this.set(produce((state: ShellState) => { state.launch = instance; state.phase = { kind: "idle" }; state.inserting = null; state.cover = false; }));
    const draft = this.state.draft;
    if (!draft) return;
    const entry: LibraryEntry = { path: draft.path, name: draft.name, platform: draft.platform, emulator: draft.selectedEmulator, playedAt: Date.now() };
    this.set("recent", (recent: LibraryEntry[]) => [entry, ...recent.filter(item => item.path !== entry.path)].slice(0, RECENT_LIMIT));
  }

  finished(error?: string) {
    if (error) this.fail(new Error(error));
    this.set(produce((state: ShellState) => { state.request = null; state.launch = null; state.menu = null; state.phase = { kind: "idle" }; state.inserting = null; state.cover = false; }));
    this.navigate("/", true);
  }

  exitGame() {
    const launch = this.state.launch;
    if (!launch) return;
    const path = this.state.draft?.path ?? null;
    this.set(produce((state: ShellState) => { state.closing = path; state.request = null; state.launch = null; state.menu = null; state.phase = { kind: "idle" }; }));
    this.navigate("/", true);
    const closed = () => { if (this.state.closing === path) this.set("closing", null); };
    this.closed = launch.closed.then(closed, closed);
    launch.close();
  }

  closeInspect() {
    this.preparation?.abort();
    this.set(produce((state: ShellState) => { state.launchableId = null; state.draft = null; state.phase = { kind: "idle" }; }));
    this.navigate("/", true);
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
    if (request.kind === "package") return void this.open({ path: request.path, name: request.path.split(/[\\/]/).pop() ?? request.path, emulator: request.emulator ?? "", platform: "" }, "launch");
    this.set("request", request.options);
    this.set("phase", { kind: "launching", name: request.options.command });
    this.navigate("/game", true);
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
    shell.notifications.start();
    contentChanged();
    window.Polymer.library.addEventListener("contentchange", contentChanged);
    void Promise.resolve(localStorage.getItem(RECENT_KEY)).then(stored => {
      const recent = JSON.parse(stored || "[]");
      if (Array.isArray(recent)) shell.update("recent", recent);
    }).catch(() => {}).finally(() => { recentLoaded = true; });
    window.Polymer.controllers.addEventListener("playerchange", shell.playerChanged);
    if (shell.state.launch) navigate("/game", { replace: true });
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
  if (!shell) throw new Error("SLOT-1 shell is unavailable");
  return shell;
}
