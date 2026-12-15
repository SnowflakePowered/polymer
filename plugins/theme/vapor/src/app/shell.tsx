import { createContext, useContext, type ParentProps } from "solid-js";
import { produce, reconcile, unwrap } from "solid-js/store";
import { useNavigate } from "@solidjs/router";
import type { LibraryActivity, LibraryEntry, LibrarySnapshot } from "@polymer-fe/frontend/library-state";
import { LAUNCH_BLOCKED_CODES } from "@polymer-fe/frontend/launch";
import type { Notification } from "@polymer-fe/frontend/notifications";
import { StartupRequests, type StartupRequest } from "@polymer-fe/frontend/startup";
import { ShellCore } from "@polymer-fe/solid/shell";
import { PlatformShaders, type PlatformShader } from "@polymer-fe/frontend/shaders";
import type { EmulatorConfiguration, LaunchInstance, LaunchRequest, PackageConfiguration } from "@polymer-fe/frontend";
import { useNavigation, type SoundBoard } from "../ui";

const RECENT_KEY = "polymer.vapor.recent";
const RECENT_LIMIT = 30;

export type Phase =
  | { kind: "idle" }
  | { kind: "preparing"; name: string; path: string }
  | { kind: "launching"; name: string };
export type LibrarySort = "title" | "platform" | "added";
export const SCREEN_LAYOUTS = { stacked: "Top and bottom", "side-by-side": "Side by side", hybrid: "Hybrid" } as const;
export type ScreenLayout = keyof typeof SCREEN_LAYOUTS;
export type ShellState = {
  phase: Phase;
  games: LibraryEntry[];
  total: number;
  filtered: boolean;
  activities: LibraryActivity[];
  platforms: string[];
  query: { text: string; platform: string | null; sort: LibrarySort };
  recent: LibraryEntry[];
  launchableId: string | null;
  draft: PackageConfiguration | null;
  request: LaunchRequest | null;
  launch: LaunchInstance | null;
  closing: string | null;
  audio: { available: boolean; volume: number; muted: boolean };
  notifications: Record<string, Notification>;
  menu: "main" | "quick" | "order" | "shader" | "states" | null;
  screenLayout: ScreenLayout;
  shader: PlatformShader;
};

const startup = new StartupRequests(window.Polymer.scraping);
import.meta.hot?.dispose(() => startup.dispose());

export class Shell extends ShellCore<ShellState> {
  readonly shaders = new PlatformShaders();
  private preparation: AbortController | null = null;
  private queryTimer: ReturnType<typeof setTimeout> | undefined;

  constructor(readonly navigate: (path: string, replace?: boolean) => void, private readonly sounds: SoundBoard) {
    super({
      phase: { kind: "idle" }, games: [], total: 0, filtered: false, activities: [], platforms: [],
      query: { text: "", platform: null, sort: "title" }, recent: [],
      launchableId: null, draft: null, request: null, launch: window.Polymer.emulator.activeLaunch, closing: null,
      audio: { available: false, volume: 1, muted: false }, notifications: {}, menu: null, screenLayout: "stacked",
      shader: { preset: null, enabled: true },
    }, { key: RECENT_KEY, limit: RECENT_LIMIT });
  }

  query(change: Partial<ShellState["query"]>) {
    this.set("query", change);
    clearTimeout(this.queryTimer);
    this.queryTimer = setTimeout(() => {
      const { text, platform, sort } = this.state.query;
      this.library.setQuery({ text, platforms: platform ? [platform] : [], sort, descending: sort === "added" });
    }, 200);
  }

  async open(game: Pick<LibraryEntry, "path" | "name" | "emulator">, then: "details" | "launch") {
    if (this.state.closing) return;
    if (window.Polymer.emulator.activeLaunch) return this.fail(new Error("Close the running game before opening another one"));
    this.preparation?.abort();
    const preparation = this.preparation = new AbortController();
    this.set("phase", { kind: "preparing", name: game.name, path: game.path });
    if (then === "launch") this.navigate("/game");
    try {
      const resolved = await this.games.resolve(game.path, game.emulator || undefined, preparation.signal);
      if (preparation.signal.aborted) return;
      this.set("launchableId", resolved.launchableId);
      this.set("draft", resolved.draft);
      this.set("phase", { kind: "idle" });
      if (then === "launch") await this.launch();
      else this.navigate("/details");
    } catch (error) {
      if (preparation.signal.aborted) return;
      this.fail(error);
      if (then === "launch") this.leave(error);
    }
  }

  async launch() {
    const { launchableId, draft } = this.state;
    if (!launchableId || !draft) return;
    this.sounds.play("launch");
    this.set("phase", { kind: "launching", name: draft.name });
    this.navigate("/game", true);
    try {
      this.set("request", await this.games.launch(launchableId, structuredClone(unwrap(draft))));
    } catch (error) {
      this.fail(error);
      this.leave(error);
    }
  }

  private leave(error: unknown) {
    const code = (error as { code?: string })?.code ?? "";
    const platform = this.state.draft?.platform;
    if (platform && LAUNCH_BLOCKED_CODES.includes(code)) this.navigate(`/storage?platform=${encodeURIComponent(platform)}`, true);
    else this.navigate("/", true);
  }

  started(instance: LaunchInstance) {
    this.set("launch", instance);
    this.set("phase", { kind: "idle" });
    this.remember();
  }

  finished(error?: string) {
    if (error) this.fail(new Error(error));
    this.set(produce((state: ShellState) => { state.request = null; state.launch = null; state.menu = null; state.phase = { kind: "idle" }; }));
    this.navigate("/", true);
  }

  exitGame(resumable = false) {
    const launch = this.state.launch;
    if (!launch) return;
    const path = this.state.draft?.path ?? null;
    this.shaders.stop();
    this.set(produce((state: ShellState) => { state.closing = path; state.request = null; state.launch = null; state.menu = null; state.phase = { kind: "idle" }; }));
    this.navigate("/", true);
    const closed = () => { if (this.state.closing === path) this.set("closing", null); };
    launch.closed.then(closed, closed);
    launch.close({ resumable });
  }

  closeDetails() {
    this.preparation?.abort();
    this.set(produce((state: ShellState) => { state.launchableId = null; state.draft = null; state.phase = { kind: "idle" }; }));
    this.navigate("/", true);
  }

  emulator() {
    const draft = this.state.draft;
    return draft?.candidates.find(item => item.id === draft.selectedEmulator) ?? draft?.candidates[0];
  }

  private editEmulator(id: string, change: (emulator: EmulatorConfiguration) => void) {
    const index = this.state.draft?.candidates.findIndex(item => item.id === id) ?? -1;
    if (index >= 0) this.set("draft", "candidates", index, produce(change));
  }

  selectEmulator(value: string | null) {
    const { draft, launchableId } = this.state;
    if (!draft || !launchableId) return;
    const fallback = draft.candidates.find(item => item.id === draft.platformEmulator)?.id ?? draft.candidates[0]?.id ?? "";
    this.set("draft", { gameEmulator: value, selectedEmulator: value ?? fallback });
    void window.Polymer.configuration.select(launchableId, value).catch(this.fail);
  }

  selectLayout(group: number, port: number, layout: string) {
    const emulator = this.emulator();
    if (emulator) this.editEmulator(emulator.id, candidate => { candidate.groups[group].ports[port].selectedLayout = layout; });
  }

  configure(group: string, option: string, value: boolean | number | string | null) {
    const { launchableId } = this.state;
    const emulator = this.emulator();
    if (!launchableId || !emulator) return;
    const values = structuredClone(unwrap(emulator.userConfiguration)) as Record<string, Record<string, boolean | number | string | null>>;
    (values[group] ||= {})[option] = value;
    this.editEmulator(emulator.id, candidate => { candidate.userConfiguration = values; });
    void window.Polymer.configuration.configure(launchableId, emulator.id, values).then(result => {
      const index = this.state.draft?.candidates.findIndex(item => item.id === emulator.id) ?? -1;
      if (!result || index < 0) return;
      this.set("draft", "candidates", index, "configuration", reconcile(result.configuration, { key: "key" }));
      this.set("draft", "candidates", index, "userConfiguration", reconcile(result.userConfiguration));
    }).catch(this.fail);
  }

  readonly accept = (request: StartupRequest) => {
    if (request.kind === "scrape") return void this.library.import(request.path);
    if (request.kind === "package") return void this.open({ path: request.path, name: request.path.split(/[\\/]/).pop() ?? request.path, emulator: request.emulator ?? "" }, "launch");
    this.set("request", request.options);
    this.set("phase", { kind: "launching", name: request.options.command });
    this.navigate("/game", true);
  };

  protected override snapshot(snapshot: LibrarySnapshot) {
    super.snapshot(snapshot);
    this.set("filtered", snapshot.filtered);
  }

  protected override playerMessage(index: number) {
    return `Connected as player ${index + 1}`;
  }
}

const ShellContext = createContext<Shell>();

export function ShellProvider(props: ParentProps) {
  const navigate = useNavigate();
  const shell = new Shell((path, replace = false) => navigate(path, { replace }), useNavigation().sounds);
  shell.mount(startup, () => {
    void window.Polymer.library.games.platforms().then(platforms => shell.update("platforms", platforms)).catch(() => {});
    if (shell.state.launch) navigate("/game", { replace: true });
  });
  return <ShellContext.Provider value={shell}>{props.children}</ShellContext.Provider>;
}

export function useShell() {
  const shell = useContext(ShellContext);
  if (!shell) throw new Error("Vapor shell is unavailable");
  return shell;
}
