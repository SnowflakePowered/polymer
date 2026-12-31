import { Show, createStore, reconcile, createEffect, createMemo, createSignal, onCleanup, onSettled, type ParentProps } from "solid-js";
import { ShellContext } from "./shell-context";
import { LibraryState } from "@polymer-fe/frontend/library-state";
import { useLocation, useNavigate } from "@solidjs/router";
import type { LaunchRequest, PackageConfiguration } from "@polymer-fe/frontend";
import type { ControllerDevice } from "@polymer-fe/frontend";
import { NotificationProvider } from "../components/notifications/NotificationProvider";
import { ToastRegion } from "../components/notifications/ToastRegion";
import { InputNavigation } from "../components/InputNavigation";
import { PauseDecorator } from "../features/game/PauseDecorator";
import { GameSaveProfiles } from "../features/details/game-save-profiles";
import { ConfirmDialog, ColorModeProvider, useNavigation } from "../ui";
import { errorMessage } from "@polymer-fe/frontend/format";
import { GameLauncher, LaunchCancelled, type LaunchConfirmation, type LaunchDownload } from "@polymer-fe/frontend/launch";
import { PauseRegistry } from "@polymer-fe/frontend/pause";
import { PlayerAssignments } from "@polymer-fe/frontend/players";
import { PlatformShaders } from "@polymer-fe/frontend/shaders";
import { StartupRequests, type StartupRequest } from "@polymer-fe/frontend/startup";
import type { LauncherState, LibraryQueryState, RecentGame, ShellModel } from "./models";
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
  const returnPath = createMemo<string>((previous = "/") => {
    const path = location.pathname;
    return path === "/" || path === "/home" ? path : previous;
  });
  const navigation = useNavigation();
  const [model, setModel] = createStore<ShellModel>({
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
  let recentLoaded = false;
  let colorModeLoaded = false;
  let cursorStyleLoaded = false;
  let moireLoaded = false;
  onSettled(() => {
    void readAppearance(COLOR_MODE_KEY).then(mode => {
      colorModeLoaded = true;
      setModel(state => { state.colorMode = mode === "dark" ? "dark" : "light"; });
    });
    void readAppearance(CURSOR_STYLE_KEY).then(style => {
      cursorStyleLoaded = true;
      setModel(state => { state.cursorStyle = style === "switch1" ? "switch1" : "switch2"; });
    });
    void readAppearance(MOIRE_KEY).then(enabled => {
      moireLoaded = true;
      setModel(state => { state.moireBackground = enabled !== "off"; });
    });
    if (model.launch) navigate(gamePath("play"), { replace: true });
    void readRecent().then((recent) => {
      recentLoaded = true;
      setModel(state => { state.recent = recent; });
    });
  });
  const [launchDownload, setLaunchDownload] = createSignal<LaunchDownload | null>(null);
  const [confirmation, setConfirmation] = createSignal<LaunchConfirmation | null>(null);
  const games = new GameLauncher(window.Polymer, setLaunchDownload, setConfirmation);
  const pauses = new PauseRegistry();
  const shaders = new PlatformShaders();
  let detection: AbortController | null = null;
  let toastTimer: ReturnType<typeof setTimeout> | undefined;

  const go = (path: string, replace = false) => navigate(path, { replace });
  const gamePath = (page: "launching" | "play" | "reorder", request: LaunchRequest | null | undefined = model.request ?? model.launch?.request, draft = model.draft, id = model.launchableId) => {
    const platform = request?.machine ?? draft?.platform ?? "";
    const game = (request ? request.launchSet?.[request.initialDiscIndex ?? 0]?.id : id) ?? "external";
    return `/game/${encodeURIComponent(platform)}/${encodeURIComponent(game)}/${page}`;
  };
  const fail = (error: unknown) => {
    if (error instanceof LaunchCancelled) {
      setModel(state => { state.launcher = { kind: "idle" }; });
      return go("/", true);
    }
    const message = errorMessage(error);
    setModel(state => {
      state.error = message;
      state.launcher = { kind: "error", message };
    });
    if (GameLauncher.isBlocked(error) && model.draft) {
      go(`/storage?platform=${encodeURIComponent(model.draft.platform)}`, true);
    } else go("/", true);
  };

  const showControllerToast = (source: ControllerDevice, index: number) => {
    if (toastTimer) clearTimeout(toastTimer);
    setModel(state => { state.controllerToast = { name: source.name, index }; });
    toastTimer = setTimeout(() => setModel(state => { state.controllerToast = null; }), 3200);
  };
  const assignments = new PlayerAssignments(window.Polymer.controllers);
  const playersChanged = () => {
    for (const player of assignments.changed()) showControllerToast(player.controller, player.index);
  };
  window.Polymer.controllers.addEventListener("playerchange", playersChanged);

  const prepare = async (path: string, emulator: string | undefined, destination: "details" | "launch") => {
    if (destination === "launch" && !await games.confirmLaunch()) return;
    detection?.abort();
    const preparation = new AbortController();
    detection = preparation;
    setModel(state => {
      state.error = "";
      state.launcher = { kind: "detecting", name: path.split(/[\\/]/).pop() || path, path };
    });
    if (destination === "launch") {
      setModel(state => {
        state.request = null;
        state.surfaces = [];
      });
      go("/game/launching");
    }
    try {
      const resolved = await games.resolve(path, emulator, preparation.signal);
      if (preparation.signal.aborted) return;
      setModel(state => {
        state.launchableId = resolved.launchableId;
        state.draft = resolved.draft;
      });
      if (destination === "details") {
        setModel(state => { reconcile({ kind: "details", path } satisfies LauncherState)(state.launcher); });
        go("/details");
      } else {
        await beginLaunch(resolved.launchableId, resolved.draft, preparation.signal);
      }
    } catch (error) {
      if (!preparation.signal.aborted) fail(error);
    }
  };

  const beginLaunch = async (launchableId: NonNullable<ShellModel["launchableId"]>, draft: PackageConfiguration, signal?: AbortSignal) => {
    if (!signal && !await games.confirmLaunch()) return;
    setModel(state => {
      state.request = null;
      reconcile({ kind: "launching", name: draft.name } satisfies LauncherState)(state.launcher);
    });
    go(gamePath("launching", null, draft, launchableId), true);
    try {
      const storage = await GameSaveProfiles.storage(draft.platform, launchableId);
      if (signal?.aborted) return;
      const request = await games.launch(launchableId, draft, storage);
      if (signal?.aborted) return window.Polymer.emulator.discard(request);
      setModel(state => {
        state.surfaces = structuredClone(request.surfaces);
        state.request = request;
      });
    } catch (error) {
      if (!signal?.aborted) fail(error);
    }
  };

  const launchDraft = (draft = model.draft || undefined) => {
    if (model.launchableId && draft) void beginLaunch(model.launchableId, draft);
  };
  const launchRecent = (game: RecentGame) => {
    navigation.sounds.play("launch");
    void prepare(game.path, game.emulator || undefined, "launch");
  };
  const showDetails = (game: RecentGame) => void prepare(game.path, game.emulator || undefined, "details");
  const cancelDetails = () => {
    detection?.abort();
    setModel(state => {
      state.launcher = { kind: "idle" };
      state.launchableId = null;
      state.draft = null;
      state.error = "";
    });
    go("/", true);
  };
  const closeGame = (resumable = false) => {
    const launch = model.launch;
    if (!launch) return;
    shaders.stop();
    setModel(state => {
      state.pauseOpen = false;
      state.gamepadOpen = false;
      state.launcher = { kind: "closing", name: model.draft?.name ?? "", resumable };
    });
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
    setModel(state => {
      const index = state.recent.findIndex(entry => entry.path === recent.path && entry.emulator === recent.emulator);
      const entry = index < 0 ? recent : Object.assign(state.recent[index], recent);
      if (index === 0) return;
      if (index > 0) state.recent.splice(index, 1);
      state.recent.unshift(entry);
      state.recent.splice(RECENT_LIMIT);
    });
  };

  const libraryState = new LibraryState(window.Polymer.library, window.Polymer.jobs, snapshot => {
    setModel(state => {
      reconcile(snapshot.games, "path")(state.libraryGames);
      state.libraryTotal = snapshot.total;
      state.libraryFiltered = snapshot.filtered;
      reconcile(snapshot.activities, "id")(state.libraryActivities);
    });
  }, fail);
  libraryState.start();
  onCleanup(() => libraryState.dispose());
  let queryTimer: ReturnType<typeof setTimeout> | undefined;
  const queryLibrary = (query: Partial<LibraryQueryState>) => {
    setModel(state => { Object.assign(state.libraryQuery, query); });
    clearTimeout(queryTimer);
    queryTimer = setTimeout(() => {
      const { text, platforms, sort } = model.libraryQuery;
      libraryState.setQuery({ text, platforms: [...platforms], sort, descending: sort === "added" });
    }, query.platforms ? 0 : 200);
  };
  const loadMoreGames = () => libraryState.loadMore();

  const acceptStartup = (request: StartupRequest) => {
    if (request.kind === "scrape") {
      setModel(state => { state.error = ""; });
      void libraryState.import(request.path);
      return;
    }
    if (request.kind === "package") {
      void prepare(request.path, request.emulator, "launch");
      return;
    }
    setModel(state => {
      state.request = request.options;
      state.surfaces = structuredClone(request.options.surfaces);
      state.launcher = { kind: "launching", name: request.options.command };
    });
    go(gamePath("launching", request.options), true);
  };
  onSettled(() => startup.accept(acceptStartup));

  createEffect(() => JSON.stringify({ version: 2, entries: model.recent }), serialized => {
    if (recentLoaded) {
      void Promise.resolve(localStorage.setItem(RECENT_KEY, serialized))
        .catch(() => {});
    }
  });
  createEffect(() => model.colorMode, mode => {
    if (colorModeLoaded) {
      void Promise.resolve(localStorage.setItem(COLOR_MODE_KEY, mode)).catch(() => {});
    }
  });
  createEffect(() => model.cursorStyle, style => {
    document.documentElement.setAttribute("data-cursor-style", style);
    if (cursorStyleLoaded) {
      void Promise.resolve(localStorage.setItem(CURSOR_STYLE_KEY, style)).catch(() => {});
    }
  });
  createEffect(() => model.moireBackground, enabled => {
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
    <ShellContext value={{
      games,
      pauses,
      shaders,
      launchDownload,
      model,
      setModel,
      navigate: go,
      leavePage: () => go(returnPath()),
      returnPath,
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
      importFile: handle => libraryState.import(handle),
    }}>
      <ColorModeProvider mode={model.colorMode}><NotificationProvider><div class="horizon-shell-root">
        <div class="horizon-shell-content">{props.children}</div>
        <InputNavigation />
        <Show when={confirmation()}>{prompt => <PauseDecorator>
          <ConfirmDialog open title={prompt().title} description={prompt().description} confirmLabel={prompt().confirm}
            onClose={() => prompt().answer(false)} onConfirm={() => prompt().answer(true)} />
        </PauseDecorator>}</Show>
        <ToastRegion />
      </div></NotificationProvider></ColorModeProvider>
    </ShellContext>
  );
}
