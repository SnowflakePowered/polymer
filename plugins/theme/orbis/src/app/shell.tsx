import { flush, reconcile, createContext, createTrackedEffect, onCleanup, untrack, useContext, type ParentProps, snapshot } from "solid-js";
import { useNavigate } from "@solidjs/router";
import type { LibraryActivity, LibraryEntry } from "@polymer-fe/frontend/library-state";
import type { Notification } from "@polymer-fe/frontend/notifications";
import { StartupRequests, type StartupRequest } from "@polymer-fe/frontend/startup";
import { ShellCore } from "@polymer-fe/solid/shell";
import type { EmulatorConfiguration, LaunchInstance, LaunchRequest, PackageConfiguration } from "@polymer-fe/frontend";
import { GameLauncher } from "@polymer-fe/frontend/launch";
import { SaveLibrary } from "@polymer-fe/frontend/saves";
import { platformName } from "@polymer-fe/frontend/platform";
import { PlatformShaders, type PlatformShader } from "@polymer-fe/frontend/shaders";
import { HomeControl } from "../home/control";
import { NoticeLog } from "./notices";
import { Themes } from "./themes";

const RECENT_KEY = "polymer.orbis.recent";
export const SAVE_PROFILE_PREFIX = "polymer.orbis.saveProfile.";
const RECENT_LIMIT = 60;
export const SPLASH_MS = 700;

export type Phase =
  | { kind: "idle" }
  | { kind: "preparing"; name: string; path: string; platform: string }
  | { kind: "launching"; name: string };
export type Prepared = { launchableId: string; draft: PackageConfiguration };
export type ShellState = {
  phase: Phase;
  games: LibraryEntry[];
  total: number;
  activities: LibraryActivity[];
  recent: LibraryEntry[];
  prepared: Record<string, Prepared>;
  launchableId: string | null;
  draft: PackageConfiguration | null;
  request: LaunchRequest | null;
  launch: LaunchInstance | null;
  closing: string | null;
  splash: { path: string; name: string } | null;
  audio: { available: boolean; volume: number; muted: boolean };
  notifications: Record<string, Notification>;
  menu: "pause" | "states" | "shaders" | "preset" | "resolution" | "custom" | "order" | "exit" | null;
  shader: PlatformShader;
  covered: boolean;
};
export type OptionValue = boolean | number | string | null;
export type Title = Pick<LibraryEntry, "path" | "name" | "emulator" | "platform">;

const startup = new StartupRequests(window.Polymer.scraping);
import.meta.hot?.dispose(() => startup.dispose());

export { platformName };

export class Shell extends ShellCore<ShellState> {
  readonly home = new HomeControl();
  readonly themes = new Themes();
  readonly notices = new NoticeLog();
  readonly shaders = new PlatformShaders();
  private preparation: AbortController | null = null;
  private closed: Promise<void> = Promise.resolve();

  constructor(readonly navigate: (path: string, replace?: boolean) => void) {
    super({
      phase: { kind: "idle" }, games: [], total: 0, activities: [], recent: [], prepared: {},
      launchableId: null, draft: null, request: null, launch: window.Polymer.emulator.activeLaunch, closing: null, splash: null,
      audio: { available: false, volume: 1, muted: false }, notifications: {}, menu: null, shader: { preset: null, enabled: true }, covered: false,
    }, { key: RECENT_KEY, limit: RECENT_LIMIT });
  }

  game(path: string | null | undefined) {
    return this.state.games.find(entry => entry.path === path);
  }

  dismissNotice(id: string) {
    this.notices.dismiss(id);
    this.notifications.dismiss(id);
  }

  lastPlayed(path: string) {
    return this.state.recent.find(entry => entry.path === path)?.playedAt || this.game(path)?.playedAt || 0;
  }

  /** Resolves a game's launch configuration, once per opened LiveArea. */
  async prepare(game: Title) {
    if (this.state.prepared[game.path]) return this.state.prepared[game.path];
    this.preparation?.abort();
    const preparation = this.preparation = new AbortController();
    const resolved = await this.games.resolve(game.path, game.emulator || undefined, preparation.signal)
      .catch(error => { if (preparation.signal.aborted) return null; throw error; });
    if (!resolved || preparation.signal.aborted) return null;
    this.update(state => { state.prepared[game.path] = resolved; });
    return resolved;
  }

  forget(path: string) {
    this.update(state => { delete state.prepared[path]; });
  }

  private async gameId(path: string) {
    const launchable = await window.Polymer.library.launchables.find(path);
    if (!launchable) throw new Error("This game is no longer in the library.");
    return launchable.parentBinaryId ?? launchable.binaryId;
  }

  async refreshMetadata(path: string) {
    await window.Polymer.scraping.start(await this.gameId(path));
  }

  async removeGame(path: string) {
    const game = await window.Polymer.library.games.get(await this.gameId(path));
    if (!game) throw new Error("This game is no longer in the library.");
    await window.Polymer.library.games.delete(game.id);
    const paths = new Set(game.launchables.map(item => item.uri));
    const remaining = this.state.games.filter(entry => !paths.has(entry.path));
    this.update(state => {
      if (remaining.length < state.games.length) state.total = Math.max(0, state.total - 1);
      state.games = remaining;
      state.recent = state.recent.filter(entry => !paths.has(entry.path));
      for (const path of paths) delete state.prepared[path];
    });
    this.home.remove(paths);
    this.home.layout.reconcile(remaining);
    flush();
    this.home.layout.removeEmptyPages();
    if (this.home.folder() && !this.home.layout.state.folders[this.home.folder()!]) this.home.enter(null);
    this.home.go(this.home.page());
  }

  private async launchStorage(launchableId: string, platform: string) {
    const id = await localStorage.getItem(SAVE_PROFILE_PREFIX + launchableId);
    if (!id) return;
    const volumes = (await window.Polymer.consolestorage.Storage.list()).filter(volume => volume.platform === platform);
    const profile = volumes.find(volume => volume.id === id);
    const devices = window.Polymer.machine(platform)?.storageDevices ?? [];
    if (profile?.kind === "memoryCard") {
      const card = devices.find(device => device.isUserStorage && device.isRaw);
      if (card) return { [card.id]: id };
    }
    if (profile?.kind === "saveRepo") {
      const device = devices.find(device => ["nand", "ctrnand", "mlc", "hdd", "emmc", "ms0"].includes(device.id));
      if (device) {
        const nand = volumes.find(volume => volume.kind === "nand") ?? await SaveLibrary.create("nand", platform);
        return { [device.id]: [id, nand.id] };
      }
    }
    throw new Error("Save profile unavailable. Choose another profile for this game.");
  }

  /** Shows a game's splash screen and starts it. */
  async start(game: Title) {
    if (this.state.splash) return;
    await this.closed;
    if (!await this.games.confirmLaunch() || this.state.splash) return;
    this.update(state => {
      state.splash = { path: game.path, name: game.name };
      state.phase = { kind: "preparing", name: game.name, path: game.path, platform: game.platform };
    });
    const shown = new Promise(resolve => setTimeout(resolve, SPLASH_MS));
    try {
      const prepared = await this.prepare(game);
      if (!prepared) { this.update(state => { state.splash = null; state.phase = { kind: "idle" }; }); return; }
      const draft = structuredClone(snapshot(prepared.draft));
      this.update(state => {
        state.launchableId = prepared.launchableId;
        state.draft = draft;
        reconcile({ kind: "launching", name: game.name } satisfies Phase)(state.phase);
      });
      const storage = await this.launchStorage(prepared.launchableId, draft.platform);
      const request = this.games.launch(prepared.launchableId, structuredClone(draft), storage);
      request.catch(() => {});
      await shown;
      this.navigate("/game", true);
      const options = await request;
      this.update(state => { state.request = options; });
    } catch (error) {
      this.fail(error);
      this.update(state => { state.splash = null; });
      const blocked = GameLauncher.isBlocked(error);
      const platform = this.state.prepared[game.path]?.draft.platform ?? game.platform;
      this.navigate(blocked && platform ? `/settings?section=storage&platform=${encodeURIComponent(platform)}` : "/", true);
    }
  }

  started(instance: LaunchInstance) {
    this.update(state => { state.launch = instance; state.phase = { kind: "idle" }; state.splash = null; });
    this.remember();
  }

  finished(error?: string) {
    if (error) this.fail(new Error(error));
    this.leave(null);
  }

  exitGame(resumable = false) {
    const launch = this.state.launch;
    if (!launch) return;
    const path = this.state.draft?.path ?? null;
    this.leave(path);
    const closed = () => { if (this.state.closing === path) this.update(state => { state.closing = null; }); };
    this.closed = launch.closed.then(closed, closed);
    launch.close({ resumable });
  }

  private leave(closing: string | null) {
    this.shaders.stop();
    this.update(state => { state.closing = closing; state.request = null; state.launch = null; state.menu = null; state.splash = null; state.phase = { kind: "idle" }; });
    this.navigate("/", true);
  }

  selectEmulator(path: string, value: string) {
    const prepared = this.state.prepared[path];
    if (!prepared) return;
    const { draft, launchableId } = prepared;
    const automatic = value === (draft.candidates.find(item => item.id === draft.platformEmulator)?.id ?? draft.candidates[0]?.id);
    this.update(state => { Object.assign(state.prepared[path].draft, { gameEmulator: automatic ? null : value, selectedEmulator: value }); });
    void window.Polymer.configuration.select(launchableId, automatic ? null : value).catch(this.fail);
  }

  /** Saves one option of the emulator chosen for a game, which may change what else it offers. */
  configure(path: string, group: string, option: string, value: OptionValue) {
    const prepared = this.state.prepared[path];
    const emulator = prepared?.draft.candidates.find(item => item.id === prepared.draft.selectedEmulator);
    if (!prepared || !emulator) return;
    const values = structuredClone(snapshot(emulator.userConfiguration)) as Record<string, Record<string, OptionValue>>;
    (values[group] ||= {})[option] = value;
    const chosen = (candidate: EmulatorConfiguration) => candidate.id === emulator.id;
    this.update(state => {
      const candidate = state.prepared[path]?.draft.candidates.find(chosen);
      if (candidate) reconcile(values)(candidate.userConfiguration);
    });
    void window.Polymer.configuration.configure(prepared.launchableId, emulator.id, values).then(result => {
      if (!result || this.state.prepared[path]?.launchableId !== prepared.launchableId) return;
      this.update(state => {
        const candidate = state.prepared[path]?.draft.candidates.find(chosen);
        if (!candidate) return;
        reconcile(result.configuration, "key")(candidate.configuration);
        reconcile(result.userConfiguration)(candidate.userConfiguration);
      });
    }).catch(this.fail);
  }

  readonly accept = (request: StartupRequest) => {
    if (request.kind === "scrape") return void this.library.import(request.path);
    if (request.kind === "package") return void this.start({ path: request.path, name: request.path.split(/[\\/]/).pop() ?? request.path, emulator: request.emulator ?? "", platform: "" });
    this.update(state => {
      state.request = request.options;
      state.phase = { kind: "launching", name: request.options.command };
    });
    this.navigate("/game", true);
  };
}

const ShellContext = createContext<Shell>();

export function ShellProvider(props: ParentProps) {
  const navigate = useNavigate();
  const shell = new Shell((path, replace = false) => navigate(path, { replace }));
  shell.mount(startup, () => {
    shell.library.setQuery({ sort: "title" });
    if (shell.state.launch) navigate("/game", { replace: true });
  });
  onCleanup(shell.themes.mount(shell.fail));
  onCleanup(() => shell.home.dispose());
  createTrackedEffect(() => {
    const current = Object.fromEntries(Object.entries(shell.state.notifications).map(([id, item]) => [id, { ...item }]));
    untrack(() => shell.notices.follow(current));
  });
  createTrackedEffect(() => {
    const { games, total } = shell.state;
    if (games.length < total) return shell.library.loadMore();
    if (shell.home.layout.state.ready && total) shell.home.layout.reconcile(games);
  });
  return <ShellContext value={shell}>{props.children}</ShellContext>;
}

export function useShell() {
  const shell = useContext(ShellContext);
  if (!shell) throw new Error("Orbis shell is unavailable");
  return shell;
}
