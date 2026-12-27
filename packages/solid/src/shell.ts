import { createStore, reconcile, type NoFn, type StoreSetter, createSignal, createEffect, onSettled, snapshot } from "solid-js";
import { usePauseLease } from "./game";
import { errorMessage } from "@polymer-fe/frontend/format";
import { LibraryState, type LibraryActivity, type LibraryEntry, type LibrarySnapshot } from "@polymer-fe/frontend/library-state";
import { GameLauncher, LaunchCancelled, type LaunchConfirmation, type LaunchDownload } from "@polymer-fe/frontend/launch";
import { NotificationCenter, type Notification } from "@polymer-fe/frontend/notifications";
import { PauseRegistry } from "@polymer-fe/frontend/pause";
import { PlayerAssignments } from "@polymer-fe/frontend/players";
import { RecentGames } from "@polymer-fe/frontend/recent";
import type { StartupRequest, StartupRequests } from "@polymer-fe/frontend/startup";
import type { EmulatorConfiguration, LaunchInstance, PackageConfiguration } from "@polymer-fe/frontend";

export type ShellCoreState = {
  phase: { kind: string };
  games: LibraryEntry[];
  total: number;
  activities: LibraryActivity[];
  recent: LibraryEntry[];
  draft: PackageConfiguration | null;
  launch: LaunchInstance | null;
  audio: { available: boolean; volume: number; muted: boolean };
  notifications: Record<string, Notification>;
};

export type RecentOptions = Readonly<{ key: string; limit: number }>;

export abstract class ShellCore<S extends ShellCoreState> {
  readonly state: S;
  readonly update: StoreSetter<S>;
  private readonly progress = createSignal<LaunchDownload | null>(null);
  readonly download = this.progress[0];
  private readonly confirmation = createSignal<LaunchConfirmation | null>(null);
  readonly launchConfirmation = this.confirmation[0];
  readonly games = new GameLauncher(window.Polymer, this.progress[1], this.confirmation[1]);
  readonly pauses = new PauseRegistry();
  readonly recents: RecentGames;
  readonly library: LibraryState;
  readonly notifications: NotificationCenter;
  private readonly assignments = new PlayerAssignments(window.Polymer.controllers);

  abstract readonly accept: (request: StartupRequest) => void;

  constructor(initial: S, recent: RecentOptions) {
    const [state, set] = createStore<S>(initial as NoFn<S>);
    this.state = state;
    this.update = set;
    this.recents = new RecentGames(recent.key, recent.limit);
    this.library = new LibraryState(window.Polymer.library, window.Polymer.jobs, snapshot => this.snapshot(snapshot), this.fail);
    this.notifications = new NotificationCenter(window.Polymer, items => this.update(state => { reconcile(Object.fromEntries(items.map(item => [item.id, item])))(state.notifications); }));
  }

  protected snapshot(snapshot: LibrarySnapshot) {
    this.update(state => {
      reconcile(snapshot.games, "path")(state.games);
      state.total = snapshot.total;
      reconcile(snapshot.activities, "id")(state.activities);
    });
  }

  protected playerMessage(index: number) {
    return `Player ${index + 1}`;
  }

  readonly fail = (error: unknown) => {
    this.update(state => { state.phase = { kind: "idle" }; });
    if (error instanceof LaunchCancelled) return;
    this.notifications.upsert({ id: "error", title: "Something went wrong", message: errorMessage(error), state: "error" });
  };

  protected editEmulator(id: string, change: (emulator: EmulatorConfiguration) => void) {
    this.update(state => {
      const candidate = state.draft?.candidates.find(item => item.id === id);
      if (candidate) change(candidate);
    });
  }

  protected remember() {
    const draft = this.state.draft;
    if (!draft) return;
    const known = this.state.games.find(game => game.path === draft.path) ?? this.state.recent.find(game => game.path === draft.path);
    const entries = this.recents.add(snapshot(this.state.recent), draft, known?.name);
    this.update(state => { reconcile(entries, "path")(state.recent); });
  }

  setVolume(volume: number) {
    this.update(state => { state.audio.volume = volume; });
    this.state.launch?.setVolume(volume);
  }

  readonly playerChanged = () => {
    for (const player of this.assignments.changed()) this.notifications.upsert({ id: "controller", title: player.controller.name, message: this.playerMessage(player.index), state: "info" });
  };

  mount(startup: StartupRequests, ready?: () => void | (() => void)) {
    usePauseLease(this.pauses, () => this.state.launch, this.launchConfirmation);
    onSettled(() => {
      this.library.start();
      this.notifications.start();
      void this.recents.load().then(recent => { if (recent) this.update(state => { state.recent = recent; }); });
      window.Polymer.controllers.addEventListener("playerchange", this.playerChanged);
      const cleanup = ready?.();
      const stop = startup.accept(this.accept);
      return () => {
        stop();
        cleanup?.();
        this.library.dispose();
        this.notifications.dispose();
        window.Polymer.controllers.removeEventListener("playerchange", this.playerChanged);
      };
    });
    createEffect(() => this.state.launch, launch => launch ? this.notifications.watchLaunch(launch) : undefined);
    createEffect(() => this.state.recent.map(entry => ({ ...entry })), entries => this.recents.save(entries));
    createEffect(() => this.state.activities.map(activity => ({ ...activity })), activities => {
      for (const activity of activities) this.notifications.upsert({ ...activity, id: `library:${activity.id}` });
    });
  }
}
