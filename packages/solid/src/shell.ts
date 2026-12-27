import { createSignal, createTrackedEffect, onSettled, snapshot } from "solid-js";
import { createStore, reconcile } from "./state";
import { LibraryState, type LibraryActivity, type LibraryEntry, type LibrarySnapshot } from "@polymer-fe/frontend/library-state";
import { GameLauncher, type LaunchDownload } from "@polymer-fe/frontend/launch";
import { NotificationCenter, type Notification } from "@polymer-fe/frontend/notifications";
import { PauseRegistry } from "@polymer-fe/frontend/pause";
import { PlayerAssignments } from "@polymer-fe/frontend/players";
import { RecentGames } from "@polymer-fe/frontend/recent";
import type { StartupRequest, StartupRequests } from "@polymer-fe/frontend/startup";
import type { LaunchInstance, PackageConfiguration } from "@polymer-fe/frontend";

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

const message = (error: unknown) => error instanceof Error ? error.message : String(error);

export abstract class ShellCore<S extends ShellCoreState> {
  readonly state: S;
  protected readonly set: (...args: any[]) => void;
  private readonly progress = createSignal<LaunchDownload | null>(null);
  readonly download = this.progress[0];
  readonly games = new GameLauncher(window.Polymer, this.progress[1]);
  readonly pauses = new PauseRegistry();
  readonly recents: RecentGames;
  readonly library: LibraryState;
  readonly notifications: NotificationCenter;
  private readonly assignments = new PlayerAssignments(window.Polymer.controllers);

  abstract readonly accept: (request: StartupRequest) => void;

  constructor(initial: S, recent: RecentOptions) {
    const [state, set] = createStore<S>(initial);
    this.state = state;
    this.set = set as (...args: any[]) => void;
    this.recents = new RecentGames(recent.key, recent.limit);
    this.library = new LibraryState(window.Polymer.library, window.Polymer.jobs, snapshot => this.snapshot(snapshot), this.fail);
    this.notifications = new NotificationCenter(window.Polymer, items => this.set("notifications", reconcile(Object.fromEntries(items.map(item => [item.id, item])))));
  }

  protected snapshot(snapshot: LibrarySnapshot) {
    this.set("games", reconcile(snapshot.games, { key: "path" }));
    this.set("total", snapshot.total);
    this.set("activities", reconcile(snapshot.activities, { key: "id" }));
  }

  protected playerMessage(index: number) {
    return `Player ${index + 1}`;
  }

  update(...args: any[]) { this.set(...args); }

  readonly fail = (error: unknown) => {
    this.set("phase", { kind: "idle" });
    this.notifications.upsert({ id: "error", title: "Something went wrong", message: message(error), state: "error" });
  };

  protected remember() {
    const draft = this.state.draft;
    if (!draft) return;
    const known = this.state.games.find(game => game.path === draft.path) ?? this.state.recent.find(game => game.path === draft.path);
    const entries = this.recents.add(snapshot(this.state.recent), draft, known?.name);
    this.set("recent", reconcile(entries, { key: "path" }));
  }

  setVolume(volume: number) {
    this.set("audio", "volume", volume);
    this.state.launch?.setVolume(volume);
  }

  readonly playerChanged = () => {
    for (const player of this.assignments.changed()) this.notifications.upsert({ id: "controller", title: player.controller.name, message: this.playerMessage(player.index), state: "info" });
  };

  mount(startup: StartupRequests, ready?: () => void | (() => void)) {
    onSettled(() => {
      this.library.start();
      this.notifications.start();
      void this.recents.load().then(recent => { if (recent) this.set("recent", recent); });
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
    createTrackedEffect(() => this.recents.save(this.state.recent));
    createTrackedEffect(() => {
      for (const activity of this.state.activities.map(activity => ({ ...activity }))) this.notifications.upsert({ ...activity, id: `library:${activity.id}` });
    });
  }
}
