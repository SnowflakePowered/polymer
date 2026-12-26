import { ShellContext } from "./shell-context";
import { LibraryState } from "@polymer-fe/frontend/library-state";
import { useLocation, useNavigate } from "@solidjs/router";
import { batch, createEffect, onCleanup, onMount, type ParentProps } from "solid-js";
import { createStore, reconcile } from "solid-js/store";
import type { LaunchInstance, LaunchRequest, PackageConfiguration } from "@polymer-fe/frontend";
import type { ControllerDevice } from "@polymer-fe/frontend";
import { NotificationProvider } from "../components/notifications/NotificationProvider";
import { ToastRegion } from "../components/notifications/ToastRegion";
import { InputNavigation } from "../components/InputNavigation";
import { ColorModeProvider, useNavigation } from "../ui";
import { GameLauncher, LAUNCH_BLOCKED_CODES } from "@polymer-fe/frontend/launch";
import { PlayerAssignments } from "@polymer-fe/frontend/players";
import { PlatformShaders } from "@polymer-fe/frontend/shaders";
import { StartupRequests, type StartupRequest } from "@polymer-fe/frontend/startup";
import type { LibraryQueryState, RecentGame, ShellModel } from "./models";
import "./ShellProvider.css";

const RECENT_KEY = "polymer.recentGames.v2";
const COLOR_MODE_KEY = "polymer.horizon.colorMode";
const CURSOR_STYLE_KEY = "polymer.horizon.cursorStyle";
const MOIRE_KEY = "polymer.horizon.moireBackground";
const RECENT_LIMIT = 100;
const DEFAULT_AUDIO = { available: false, volume: 1, muted: false };

const startup = new StartupRequests(window.Polymer.scraping);
import.meta.hot?.dispose(() => startup.dispose());

async function readRecent(): Promise<RecentGame[]> {
  try {
    const stored = JSON.parse(await localStorage.getItem(RECENT_KEY) || "null");
    return stored?.version === 2 && Array.isArray(stored.entries)
      ? stored.entries.slice(0, RECENT_LIMIT)
      : [];
  } catch {
    return [];
  }
}

async function readAppearance(key: string) {
  try {
    return await localStorage.getItem(key);
  } catch {
    return null;
  }
}

export function ShellProvider(props: ParentProps) {
  const navigate = useNavigate();
  const location = useLocation();
  let returnPath = "/";
  createEffect(() => { if (location.pathname === "/" || location.pathname === "/home") returnPath = location.pathname; });
  const navigation = useNavigation();
  const [model, updateModel] = createStore<ShellModel>({
    launcher: { kind: "idle" },
    launchableId: null,
    draft: null,
    request: null,
    surfaces: [],
    launch: window.Polymer.emulator.activeLaunch,
    audio: { ...DEFAULT_AUDIO },
    error: "",
    recent: [],
    libraryGames: [],
    libraryTotal: 0,
    libraryFiltered: false,
    libraryQuery: { text: "", platforms: [], sort: "title" },
    librarySearchOpen: false,
    closingGame: null,
    libraryActivities: [],
    selectedGame: null,
    gamepadOpen: false,
    cursorVisible: false,
    pauseOpen: false,
    shader: { preset: null, enabled: true },
    controllerToast: null,
    colorMode: "light",
    cursorStyle: "switch2",
    moireBackground: true,
  });
  const setModel = (...path: any[]) => (updateModel as (...args: any[]) => void)(...path);
  let recentLoaded = false;
  let colorModeLoaded = false;
  let cursorStyleLoaded = false;
  let moireLoaded = false;
  onMount(() => {
    void readAppearance(COLOR_MODE_KEY).then(mode => {
      colorModeLoaded = true;
      setModel("colorMode", mode === "dark" ? "dark" : "light");
    });
    void readAppearance(CURSOR_STYLE_KEY).then(style => {
      cursorStyleLoaded = true;
      setModel("cursorStyle", style === "switch1" ? "switch1" : "switch2");
    });
    void readAppearance(MOIRE_KEY).then(enabled => {
      moireLoaded = true;
      setModel("moireBackground", enabled !== "off");
    });
    if (model.launch) navigate(gamePath("play"), { replace: true });
    void readRecent().then((recent) => {
      recentLoaded = true;
      setModel("recent", recent);
    });
  });
  const games = new GameLauncher(window.Polymer);
  const shaders = new PlatformShaders();
  let detection: AbortController | null = null;
  let closingLaunch: LaunchInstance | null = null;
  let toastTimer: ReturnType<typeof setTimeout> | undefined;

  const go = (path: string, replace = false) => navigate(path, { replace });
  const gamePath = (page: "launching" | "play" | "reorder") => {
    const request = model.request ?? model.launch?.request;
    const platform = request?.machine ?? model.draft?.platform ?? "";
    const game = (request ? request.launchSet?.[request.initialDiscIndex ?? 0]?.id : model.launchableId) ?? "external";
    return `/game/${encodeURIComponent(platform)}/${encodeURIComponent(game)}/${page}`;
  };
  const fail = (error: unknown) => {
    const message = error instanceof Error ? error.message : String(error);
    setModel("error", message);
    setModel("launcher", { kind: "error", message });
    const code = (error as { code?: string })?.code;
    if (LAUNCH_BLOCKED_CODES.includes(code || "") && model.draft) {
      go(`/storage?platform=${encodeURIComponent(model.draft.platform)}`, true);
    } else go("/", true);
  };

  const showControllerToast = (source: ControllerDevice, index: number) => {
    if (toastTimer) clearTimeout(toastTimer);
    setModel("controllerToast", { name: source.name, index });
    toastTimer = setTimeout(() => setModel("controllerToast", null), 3200);
  };
  const assignments = new PlayerAssignments(window.Polymer.controllers);
  const playersChanged = () => {
    for (const player of assignments.changed()) showControllerToast(player.controller, player.index);
  };
  window.Polymer.controllers.addEventListener("playerchange", playersChanged);

  const prepare = async (path: string, emulator: string | undefined, destination: "details" | "launch") => {
    const active = window.Polymer.emulator.activeLaunch;
    if (active && active !== closingLaunch) {
      setModel("error", "Close the active game before opening another one");
      return;
    }
    if (active) await active.closed.catch(() => {});
    detection?.abort();
    const preparation = new AbortController();
    detection = preparation;
    setModel("error", "");
    setModel("launcher", { kind: "detecting", name: path.split(/[\\/]/).pop() || path, path });
    if (destination === "launch") {
      setModel("request", null);
      setModel("surfaces", []);
      go("/game/launching");
    }
    try {
      const resolved = await games.resolve(path, emulator, preparation.signal);
      if (preparation.signal.aborted) return;
      setModel("launchableId", resolved.launchableId);
      setModel("draft", resolved.draft);
      if (destination === "details") {
        setModel("launcher", { kind: "details", path });
        go("/details");
      } else {
        await beginLaunch(resolved.launchableId, resolved.draft, preparation.signal);
      }
    } catch (error) {
      if (!preparation.signal.aborted) fail(error);
    }
  };

  const beginLaunch = async (launchableId: NonNullable<ShellModel["launchableId"]>, draft: PackageConfiguration, signal?: AbortSignal) => {
    setModel("request", null);
    setModel("launcher", { kind: "launching", name: draft.name });
    go(gamePath("launching"), true);
    try {
      const request = await games.launch(launchableId, draft);
      if (signal?.aborted) return;
      setModel("surfaces", structuredClone(request.surfaces));
      setModel("request", request);
    } catch (error) {
      if (!signal?.aborted) fail(error);
    }
  };

  const launchDraft = (draft = model.draft || undefined) => {
    if (model.launchableId && draft) void beginLaunch(model.launchableId, draft);
  };
  const launchRecent = (game: RecentGame) => {
    if (model.closingGame === game.path) return;
    navigation.sounds.play("launch");
    void prepare(game.path, game.emulator || undefined, "launch");
  };
  const showDetails = (game: RecentGame) => void prepare(game.path, game.emulator || undefined, "details");
  const cancelDetails = () => {
    detection?.abort();
    setModel("launcher", { kind: "idle" });
    setModel("launchableId", null);
    setModel("draft", null);
    setModel("error", "");
    go("/", true);
  };
  const closeGame = (resumable = false) => {
    const launch = model.launch;
    if (!launch) return;
    closingLaunch = launch;
    const path = model.draft?.path ?? null;
    shaders.stop();
    batch(() => {
      setModel("closingGame", path);
      setModel("request", null);
      setModel("launch", null);
      setModel("surfaces", []);
      setModel("pauseOpen", false);
      setModel("gamepadOpen", false);
      setModel("launcher", { kind: "idle" });
    });
    go("/", true);
    const closed = () => { if (model.closingGame === path) setModel("closingGame", null); };
    launch.closed.then(closed, closed);
    launch.close({ resumable });
  };
  const rememberGame = () => {
    const game = model.draft;
    if (!game) return;
    const emulator = game.selectedEmulator || game.candidates[0]?.id || "";
    const recent: RecentGame = {
      path: game.path,
      name: game.name,
      platform: game.platform,
      emulator,
      playedAt: Date.now(),
    };
    setModel("recent", (entries: RecentGame[]) => [
      recent,
      ...entries.filter((entry) => entry.path !== recent.path || entry.emulator !== recent.emulator),
    ].slice(0, RECENT_LIMIT));
  };

  const libraryState = new LibraryState(window.Polymer.library, window.Polymer.jobs, snapshot => {
    setModel("libraryGames", reconcile(snapshot.games, { key: "path" }));
    setModel("libraryTotal", snapshot.total);
    setModel("libraryFiltered", snapshot.filtered);
    setModel("libraryActivities", reconcile(snapshot.activities, { key: "id" }));
  }, fail);
  libraryState.start();
  onCleanup(() => libraryState.dispose());
  let queryTimer: ReturnType<typeof setTimeout> | undefined;
  const queryLibrary = (query: Partial<LibraryQueryState>) => {
    setModel("libraryQuery", query);
    clearTimeout(queryTimer);
    queryTimer = setTimeout(() => {
      const { text, platforms, sort } = model.libraryQuery;
      libraryState.setQuery({ text, platforms: [...platforms], sort, descending: sort === "added" });
    }, query.platforms ? 0 : 200);
  };
  const loadMoreGames = () => libraryState.loadMore();

  const acceptStartup = (request: StartupRequest) => {
    if (request.kind === "scrape") {
      setModel("error", "");
      void libraryState.import(request.path);
      return;
    }
    if (request.kind === "package") {
      void prepare(request.path, request.emulator, "launch");
      return;
    }
    setModel("request", request.options);
    setModel("surfaces", structuredClone(request.options.surfaces));
    setModel("launcher", { kind: "launching", name: request.options.command });
    go(gamePath("launching"), true);
  };
  onCleanup(startup.accept(acceptStartup));

  createEffect(() => {
    const entries = model.recent;
    if (recentLoaded) {
      void Promise.resolve(localStorage.setItem(RECENT_KEY, JSON.stringify({ version: 2, entries })))
        .catch(() => {});
    }
  });
  createEffect(() => {
    const mode = model.colorMode;
    if (colorModeLoaded) {
      void Promise.resolve(localStorage.setItem(COLOR_MODE_KEY, mode)).catch(() => {});
    }
  });
  createEffect(() => {
    const style = model.cursorStyle;
    document.documentElement.setAttribute("data-cursor-style", style);
    if (cursorStyleLoaded) {
      void Promise.resolve(localStorage.setItem(CURSOR_STYLE_KEY, style)).catch(() => {});
    }
  });
  createEffect(() => {
    const enabled = model.moireBackground;
    if (moireLoaded) {
      void Promise.resolve(localStorage.setItem(MOIRE_KEY, enabled ? "on" : "off")).catch(() => {});
    }
  });
  onCleanup(() => {
    detection?.abort();
    if (toastTimer) clearTimeout(toastTimer);
    clearTimeout(queryTimer);
    window.Polymer.controllers.removeEventListener("playerchange", playersChanged);
  });

  return (
    <ShellContext.Provider value={{
      shaders,
      model,
      setModel,
      navigate: go,
      leavePage: () => go(returnPath),
      gamePath,
      launchRecent,
      showDetails,
      launchDraft,
      cancelDetails,
      closeGame,
      rememberGame,
      queryLibrary,
      loadMoreGames,
      showcase: path => libraryState.showcase(path),
    }}>
      <ColorModeProvider mode={model.colorMode}><NotificationProvider><div class="horizon-shell-root">
        <div class="horizon-shell-content">{props.children}</div>
        <InputNavigation />
        <ToastRegion />
      </div></NotificationProvider></ColorModeProvider>
    </ShellContext.Provider>
  );
}
