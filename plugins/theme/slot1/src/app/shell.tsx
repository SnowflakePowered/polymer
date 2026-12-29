import { createContext, createTrackedEffect, reconcile, useContext, type ParentProps, snapshot } from "solid-js";
import { useNavigate } from "@solidjs/router";
import type { LibraryActivity, LibraryEntry } from "@polymer-fe/frontend/library-state";
import type { Notification } from "@polymer-fe/frontend/notifications";
import { StartupRequests, type StartupRequest } from "@polymer-fe/frontend/startup";
import { ShellCore } from "@polymer-fe/solid/shell";
import type { ConfigurationLayoutOption, EmulatorConfiguration, LaunchInstance, LaunchRequest, PackageConfiguration } from "@polymer-fe/frontend";
import { GameLauncher } from "@polymer-fe/frontend/launch";
import { PlatformShaders, type PlatformShader } from "@polymer-fe/frontend/shaders";
import { platformName } from "@polymer-fe/frontend/platform";
import { SaveProfiles } from "./saveProfiles";
import { CartStage } from "../ui/cart";
import { Appearance, type AppearanceSettings } from "../ui/appearance";
import departure from "../../public/fonts/DepartureMono-Regular.ttf?inline";
import satoshi from "../../public/fonts/Satoshi.ttf?inline";
import spaceGrotesk from "../../public/fonts/SpaceGrotesk.ttf?inline";

const RECENT_KEY = "polymer.slot1.recent";
const MODE_KEY = "polymer.slot1.mode";
export type ColorMode = "light" | "dark";
const FONT_KEY = "polymer.slot1.font";
export const FONTS = { "Departure Mono": departure, "Satoshi": satoshi, "Space Grotesk": spaceGrotesk } as const;
export type FontName = keyof typeof FONTS;
const APPEARANCE_KEY = "polymer.slot1.appearance";
const RECENT_LIMIT = 60;
const FAVORITES = "Favorites";
type Flag = "user.favorite" | "user.hidden";
type MarkedGame = { id: string; name: string; paths: string[] };

export type Phase =
  | { kind: "idle" }
  | { kind: "preparing"; name: string; path: string; platform: string }
  | { kind: "launching"; name: string }
  | { kind: "closing"; name: string; resumable: boolean };
export type ShellState = {
  phase: Phase;
  games: LibraryEntry[];
  total: number;
  activities: LibraryActivity[];
  platforms: string[];
  hidden: MarkedGame[];
  favorites: MarkedGame[];
  platform: string | null;
  search: string;
  mode: ColorMode;
  font: FontName;
  appearance: AppearanceSettings;
  selected: Record<string, number>;
  recent: LibraryEntry[];
  launchableId: string | null;
  draft: PackageConfiguration | null;
  request: LaunchRequest | null;
  launch: LaunchInstance | null;
  inserting: string | null;
  cover: boolean;
  unit: number;
  audio: { available: boolean; volume: number; muted: boolean };
  notifications: Record<string, Notification>;
  menu: "pause" | "states" | "shaders" | "order" | "exit" | null;
  shader: PlatformShader;
};

const startup = new StartupRequests(window.Polymer.scraping);
import.meta.hot?.dispose(() => startup.dispose());

export const WIPE_MS = 300;

export { platformName };

export class Shell extends ShellCore<ShellState> {
  readonly profiles = new SaveProfiles();
  readonly shaders = new PlatformShaders();
  private preparation: AbortController | null = null;
  private settingsWrite: Promise<{ emulator: EmulatorConfiguration; values: EmulatorConfiguration["userConfiguration"] } | void> = Promise.resolve();

  constructor(readonly navigate: (path: string, replace?: boolean) => void) {
    super({
      phase: { kind: "idle" }, games: [], total: 0, activities: [], platforms: [], hidden: [], favorites: [], platform: null, search: "", mode: "light", font: "Departure Mono", appearance: Appearance.defaults, selected: {}, recent: [],
      launchableId: null, draft: null, request: null, launch: window.Polymer.emulator.activeLaunch, inserting: null, cover: false, unit: window.innerHeight / 100,
      audio: { available: false, volume: 1, muted: false }, notifications: {}, menu: null, shader: { preset: null, enabled: true },
    }, { key: RECENT_KEY, limit: RECENT_LIMIT });
    void Promise.resolve(localStorage.getItem(MODE_KEY)).then(mode => { if (mode === "dark") this.update(state => { state.mode = "dark"; }); }, () => {});
    void Promise.resolve(localStorage.getItem(FONT_KEY)).then(font => { if (font && font in FONTS) this.update(state => { state.font = font as FontName; }); }, () => {});
    void Promise.resolve(localStorage.getItem(APPEARANCE_KEY)).then(saved => { if (saved) this.update(state => { state.appearance = { ...Appearance.defaults, ...JSON.parse(saved) }; }); }).catch(() => {});
  }

  private async marked(key: Flag) {
    const records: MarkedGame[] = [];
    for (;;) {
      const page = await window.Polymer.library.games.list({ where: { [key]: true }, metadataKeys: [], offset: records.length, limit: 120, sort: "title" });
      records.push(...page.games.map(game => ({ id: game.id, name: game.title, paths: game.launchables.map(item => item.uri) })));
      if (!page.games.length || records.length >= page.total) return records;
    }
  }

  private revision = 0;

  async refreshPlatforms() {
    const revision = ++this.revision;
    const [systems, favorites, hidden] = await Promise.all([window.Polymer.library.games.platforms(), this.marked("user.favorite"), this.marked("user.hidden")]);
    if (revision !== this.revision) return;
    const excluded = new Set(hidden.map(item => item.id));
    const platforms = favorites.some(item => !excluded.has(item.id)) ? [...systems, FAVORITES] : systems;
    this.update(state => { state.platforms = platforms; state.hidden = hidden; state.favorites = favorites; });
    if (!this.state.platform || !platforms.includes(this.state.platform)) this.choosePlatform(platforms[0] ?? null);
  }

  choosePlatform(platform: string | null, text = this.state.search) {
    this.update(state => { state.platform = platform; });
    const filter = platform === FAVORITES ? { where: { "user.favorite": true } } : { platforms: platform ? [platform] : [] };
    this.library.setQuery({ ...filter, sort: "title", text });
  }

  setMode(mode: ColorMode) {
    void Promise.resolve(localStorage.setItem(MODE_KEY, mode)).catch(() => {});
    this.update(state => { state.mode = mode; });
  }

  setFont(font: FontName) {
    void Promise.resolve(localStorage.setItem(FONT_KEY, font)).catch(() => {});
    this.update(state => { state.font = font; });
  }

  setAppearance<K extends keyof AppearanceSettings>(key: K, value: AppearanceSettings[K]) {
    this.update(state => { state.appearance[key] = value; });
    void Promise.resolve(localStorage.setItem(APPEARANCE_KEY, JSON.stringify({ ...this.state.appearance, [key]: value }))).catch(() => {});
  }

  search(text: string) {
    this.update(state => { state.search = text; });
    this.choosePlatform(this.state.platform, text);
  }

  stepPlatform(step: number) {
    const { platforms, platform } = this.state;
    if (platforms.length < 2) return;
    const index = platforms.indexOf(platform ?? "");
    this.choosePlatform(platforms[(index + step + platforms.length) % platforms.length]);
  }

  select(index: number) {
    this.update(state => { if (state.platform) state.selected[state.platform] = index; });
  }

  lastPlayed(path: string) {
    return this.state.recent.find(entry => entry.path === path)?.playedAt;
  }

  async open(game: Pick<LibraryEntry, "path" | "name" | "emulator" | "platform">, then: "inspect" | "launch") {
    if (this.state.inserting || this.state.cover) return;
    if (then === "launch" && !await this.games.confirmLaunch()) return;
    this.preparation?.abort();
    const preparation = this.preparation = new AbortController();
    this.update(state => { state.phase = { kind: "preparing", name: game.name, path: game.path, platform: game.platform }; });
    const transition = then === "launch" ? this.coverLaunch(game, preparation.signal) : undefined;
    try {
      await this.settingsWrite;
      const resolved = await this.games.resolve(game.path, game.emulator || undefined, preparation.signal);
      if (preparation.signal.aborted) return;
      this.update(state => {
        state.launchableId = resolved.launchableId;
        state.draft = resolved.draft;
        state.phase = { kind: "idle" };
      });
      if (then === "launch") await this.launch(transition, resolved, preparation.signal);
      else this.navigate("/inspect");
    } catch (error) {
      if (preparation.signal.aborted) return;
      this.fail(error);
      this.uncover(error);
    }
  }

  async launch(transition?: Promise<void>, { launchableId, draft }: Pick<ShellState, "launchableId" | "draft"> = this.state, signal?: AbortSignal) {
    if (!launchableId || !draft) return;
    if (!signal && (this.state.cover || !await this.games.confirmLaunch())) return;
    this.update(state => { state.phase = { kind: "launching", name: draft.name }; });
    try {
      await this.settingsWrite;
      const game = structuredClone(snapshot(draft));
      const launch = this.profiles.storage(launchableId, game.platform).then(storage => this.games.launch(launchableId, game, storage));
      const [request] = await Promise.all([launch, transition ?? this.coverLaunch()]);
      if (signal?.aborted) return window.Polymer.emulator.discard(request);
      this.update(state => { state.request = request; });
    } catch (error) {
      this.fail(error);
      this.uncover(error);
    }
  }

  private async coverLaunch(game?: Pick<LibraryEntry, "path" | "platform">, signal?: AbortSignal) {
    if (game) {
      this.update(state => { state.inserting = game.path; });
      await new Promise(resolve => setTimeout(resolve, CartStage.insertDuration(game.platform) * 1000));
      if (signal?.aborted) return;
    }
    this.update(state => { state.cover = true; });
    await new Promise(resolve => setTimeout(resolve, WIPE_MS));
    if (this.state.cover && !signal?.aborted) this.navigate("/game", true);
  }

  private uncover(error: unknown) {
    this.preparation?.abort();
    this.update(state => { state.inserting = null; state.cover = false; });
    const platform = this.state.draft?.platform ?? (this.state.phase.kind === "preparing" ? this.state.phase.platform : undefined);
    const blocked = platform && GameLauncher.isBlocked(error);
    this.navigate(blocked ? `/settings?section=storage&platform=${encodeURIComponent(platform)}` : "/", true);
  }

  started(instance: LaunchInstance) {
    this.update(state => { state.launch = instance; state.phase = { kind: "idle" }; state.inserting = null; state.cover = false; });
    this.remember();
  }

  finished(error?: string) {
    this.shaders.stop();
    if (error) this.fail(new Error(error));
    this.update(state => { state.request = null; state.launch = null; state.menu = null; state.phase = { kind: "idle" }; state.inserting = null; state.cover = false; });
    this.navigate("/", true);
  }

  exitGame(resumable = false) {
    const launch = this.state.launch;
    if (!launch) return;
    this.update(state => { state.menu = null; state.cover = true; state.phase = { kind: "closing", name: state.draft?.name ?? "", resumable }; });
    launch.close({ resumable });
  }

  closeInspect() {
    this.preparation?.abort();
    this.update(state => { state.launchableId = null; state.draft = null; state.phase = { kind: "idle" }; });
    this.navigate("/", true);
  }

  async inspectedGame() {
    const { draft, launchableId } = this.state;
    if (!draft) throw new Error("Select a game first.");
    const { library } = window.Polymer;
    const item = await library.launchables.find(draft.path);
    if (!item || item.id !== launchableId) throw new Error("This game has changed. Open Inspect again.");
    const game = await library.games.get(item.parentBinaryId ?? item.binaryId);
    if (!game) throw new Error("This game is no longer in the library.");
    return game;
  }

  async setFlag(id: string, flag: Flag, enabled: boolean) {
    await window.Polymer.library.metadata.set(id, flag, enabled ? true : null);
    if (flag === "user.hidden" && enabled) this.closeInspect();
    await this.refreshPlatforms();
    if (this.state.platform === FAVORITES) this.choosePlatform(FAVORITES);
  }

  async removeGame() {
    const game = await this.inspectedGame();
    await window.Polymer.library.games.delete(game.id);
    const paths = new Set(game.launchables.map(entry => entry.uri));
    this.update(state => { state.recent = state.recent.filter(entry => !paths.has(entry.path)); });
    this.closeInspect();
    this.choosePlatform(this.state.platform);
    await this.refreshPlatforms();
  }

  selectEmulator(value: string) {
    const { draft, launchableId } = this.state;
    if (!draft || !launchableId) return;
    const automatic = value === (draft.candidates.find(item => item.id === draft.platformEmulator)?.id ?? draft.candidates[0]?.id);
    this.update(state => { if (state.draft) Object.assign(state.draft, { gameEmulator: automatic ? null : value, selectedEmulator: value }); });
    void window.Polymer.configuration.select(launchableId, automatic ? null : value).catch(this.fail);
  }

  configure(group: string, option: string, value: ConfigurationLayoutOption["default"]) {
    const { draft, launchableId } = this.state;
    const emulator = draft?.candidates.find(item => item.id === draft.selectedEmulator);
    if (!emulator || !launchableId) return this.settingsWrite;
    this.settingsWrite = this.settingsWrite.then(async previous => {
      const values = previous?.emulator === emulator ? previous.values : snapshot(emulator.userConfiguration);
      const updated = { ...values, [group]: { ...values[group], [option]: value } };
      const result = await window.Polymer.configuration.configure(launchableId, emulator.id, updated);
      const saved = result?.userConfiguration ?? updated;
      this.update(state => {
        if (state.launchableId !== launchableId) return;
        const candidate = state.draft?.candidates.find(item => item.id === emulator.id);
        if (!candidate) return;
        if (result) reconcile(result.configuration, "key")(candidate.configuration);
        reconcile(saved)(candidate.userConfiguration);
      });
      return { emulator, values: saved };
    }).catch(this.fail);
    return this.settingsWrite;
  }

  readonly accept = (request: StartupRequest) => {
    if (request.kind === "scrape") return void this.library.import(request.path);
    if (request.kind === "package") return void this.open({ path: request.path, name: request.path.split(/[\\/]/).pop() ?? request.path, emulator: request.emulator ?? "", platform: "" }, "launch");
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
  const contentChanged = () => void shell.refreshPlatforms().catch(() => {});
  shell.mount(startup, () => {
    contentChanged();
    window.Polymer.library.addEventListener("contentchange", contentChanged);
    if (shell.state.launch) navigate("/game", { replace: true });
    return () => window.Polymer.library.removeEventListener("contentchange", contentChanged);
  });
  createTrackedEffect(() => {
    if (shell.state.games.length < shell.state.total) shell.library.loadMore();
  });
  return <ShellContext value={shell}>{props.children}</ShellContext>;
}

export function useShell() {
  const shell = useContext(ShellContext);
  if (!shell) throw new Error("SLOT-1 shell is unavailable");
  return shell;
}
