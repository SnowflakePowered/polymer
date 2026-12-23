import { createContext, createEffect, onCleanup, useContext, type ParentProps } from "solid-js";
import { produce, unwrap } from "solid-js/store";
import { useNavigate } from "@solidjs/router";
import type { LibraryActivity, LibraryEntry } from "@polymer-fe/frontend/library-state";
import type { Notification } from "@polymer-fe/frontend/notifications";
import { StartupRequests, type StartupRequest } from "@polymer-fe/frontend/startup";
import { ShellCore } from "@polymer-fe/solid/shell";
import type { LaunchInstance, LaunchRequest, PackageConfiguration } from "@polymer-fe/frontend";
import { LAUNCH_BLOCKED_CODES } from "@polymer-fe/frontend/launch";
import { CartStage } from "../ui/cart";
import { Appearance, type AppearanceSettings } from "../ui/appearance";

const RECENT_KEY = "polymer.slot1.recent";
const MODE_KEY = "polymer.slot1.mode";
export type ColorMode = "light" | "dark";
const FONT_KEY = "polymer.slot1.font";
/** Socket's interface fonts by name, with the file each is drawn from. */
export const FONTS = { "Departure Mono": "DepartureMono-Regular.ttf", "Satoshi": "Satoshi.ttf", "Space Grotesk": "SpaceGrotesk.ttf" } as const;
export type FontName = keyof typeof FONTS;
const APPEARANCE_KEY = "polymer.slot1.appearance";
const RECENT_LIMIT = 60;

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
  menu: "pause" | "states" | "order" | "exit" | null;
};

const startup = new StartupRequests(window.Polymer.scraping);
import.meta.hot?.dispose(() => startup.dispose());

export const WIPE_MS = 300;

export const platformName = (platform: string) => window.Polymer.machine(platform)?.name ?? platform;

export class Shell extends ShellCore<ShellState> {
  private preparation: AbortController | null = null;

  constructor(readonly navigate: (path: string, replace?: boolean) => void) {
    super({
      phase: { kind: "idle" }, games: [], total: 0, activities: [], platforms: [], platform: null, search: "", mode: "light", font: "Departure Mono", appearance: Appearance.defaults, selected: {}, recent: [],
      launchableId: null, draft: null, request: null, launch: window.Polymer.emulator.activeLaunch, inserting: null, cover: false, unit: window.innerHeight / 100,
      audio: { available: false, volume: 1, muted: false }, notifications: {}, menu: null,
    }, { key: RECENT_KEY, limit: RECENT_LIMIT });
    void Promise.resolve(localStorage.getItem(MODE_KEY)).then(mode => { if (mode === "dark") this.set("mode", "dark"); }, () => {});
    void Promise.resolve(localStorage.getItem(FONT_KEY)).then(font => { if (font && font in FONTS) this.set("font", font as FontName); }, () => {});
    void Promise.resolve(localStorage.getItem(APPEARANCE_KEY)).then(saved => { if (saved) this.set("appearance", { ...Appearance.defaults, ...JSON.parse(saved) }); }).catch(() => {});
  }

  async refreshPlatforms() {
    const platforms = await window.Polymer.library.games.platforms();
    this.set("platforms", platforms);
    if (!this.state.platform || !platforms.includes(this.state.platform)) this.choosePlatform(platforms[0] ?? null);
  }

  choosePlatform(platform: string | null) {
    this.set("platform", platform);
    this.library.setQuery({ platforms: platform ? [platform] : [], sort: "title", text: this.state.search });
  }

  setMode(mode: ColorMode) {
    void Promise.resolve(localStorage.setItem(MODE_KEY, mode)).catch(() => {});
    this.set("mode", mode);
  }

  setFont(font: FontName) {
    void Promise.resolve(localStorage.setItem(FONT_KEY, font)).catch(() => {});
    this.set("font", font);
  }

  setAppearance<K extends keyof AppearanceSettings>(key: K, value: AppearanceSettings[K]) {
    this.set("appearance", key, value);
    void Promise.resolve(localStorage.setItem(APPEARANCE_KEY, JSON.stringify(this.state.appearance))).catch(() => {});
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
      this.uncover(error);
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
      this.uncover(error);
    }
  }

  private insert(game: Pick<LibraryEntry, "path" | "platform">) {
    this.set("inserting", game.path);
    return new Promise<void>(resolve => setTimeout(resolve, CartStage.insertDuration(game.platform) * 1000));
  }

  private uncover(error: unknown) {
    this.set(produce((state: ShellState) => { state.inserting = null; state.cover = false; }));
    const platform = this.state.draft?.platform ?? (this.state.phase.kind === "preparing" ? this.state.phase.platform : undefined);
    const blocked = platform && LAUNCH_BLOCKED_CODES.includes((error as { code?: string })?.code ?? "");
    this.navigate(blocked ? `/settings?section=storage&platform=${encodeURIComponent(platform)}` : "/", true);
  }

  started(instance: LaunchInstance) {
    this.set(produce((state: ShellState) => { state.launch = instance; state.phase = { kind: "idle" }; state.inserting = null; state.cover = false; }));
    this.remember();
  }

  finished(error?: string) {
    if (error) this.fail(new Error(error));
    this.set(produce((state: ShellState) => { state.request = null; state.launch = null; state.menu = null; state.phase = { kind: "idle" }; state.inserting = null; state.cover = false; }));
    this.navigate("/", true);
  }

  exitGame(resumable = false) {
    const launch = this.state.launch;
    if (!launch) return;
    this.set(produce((state: ShellState) => { state.menu = null; state.cover = true; state.phase = { kind: "closing", name: state.draft?.name ?? "", resumable }; }));
    launch.close({ resumable });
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

  readonly accept = (request: StartupRequest) => {
    if (request.kind === "scrape") return void this.library.import(request.path);
    if (request.kind === "package") return void this.open({ path: request.path, name: request.path.split(/[\\/]/).pop() ?? request.path, emulator: request.emulator ?? "", platform: "" }, "launch");
    this.set("request", request.options);
    this.set("phase", { kind: "launching", name: request.options.command });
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
    onCleanup(() => window.Polymer.library.removeEventListener("contentchange", contentChanged));
  });
  createEffect(() => {
    if (shell.state.games.length < shell.state.total) shell.library.loadMore();
  });
  return <ShellContext.Provider value={shell}>{props.children}</ShellContext.Provider>;
}

export function useShell() {
  const shell = useContext(ShellContext);
  if (!shell) throw new Error("SLOT-1 shell is unavailable");
  return shell;
}
