import type { ConfigurationApi, ConfigurationSelection, EmulatorApi, EmulatorNotReady, GameActive, Job, JobsApi, LaunchInstance, LaunchOptions, LaunchRequest, LibraryApi, PackageConfiguration } from "./polymer";

export const DUAL_SCREEN_PLATFORMS = ["NINTENDO_3DS", "NINTENDO_N3DS"];
export const LAUNCH_BLOCKED_CODES = ["PREFLIGHT_BLOCKED", "PLATFORM_UNAVAILABLE", "NAND_REQUIRED"];

const WII = "NINTENDO_WII";
const WII_REMOTE = "WII_REMOTE_CONTROLLER";

export type ResolvedGame = { launchableId: string; draft: PackageConfiguration };
export class LaunchCancelled extends Error {}
export type LaunchConfirmation = Readonly<{
  title: string;
  description: string;
  confirm: string;
  answer(approved: boolean): void;
}>;
export type LaunchDownload = Readonly<{
  id: string;
  name: string;
  icon: string | null;
  label: string;
  stage: "preparing" | "downloading" | "extracting";
  percent: number | null;
  notification: Job;
}>;
export type AudioState = Readonly<{ available: boolean; volume: number; muted: boolean }>;
export type LaunchHandlers = {
  ready(): void;
  audio(state: AudioState): void;
  surfaces(): void;
  /** The instance closed, with an error message when it failed. */
  finished(error?: string): void;
};

const ATTACH_FRAMES = 180;
const DOWNLOAD_STAGES = { preparing: "Preparing", downloading: "Downloading", extracting: "Extracting" };

/** Resolves library paths into editable launch configurations and launch requests. */
export class GameLauncher {
  private confirming = false;

  constructor(
    private polymer: Readonly<{ library: LibraryApi; configuration: ConfigurationApi; emulator: EmulatorApi; jobs: JobsApi }>,
    private onDownload?: (progress: LaunchDownload | null) => void,
    private onConflict?: (confirmation: LaunchConfirmation | null) => void,
  ) {}

  async confirmLaunch(): Promise<boolean> {
    if (this.confirming) return false;
    const previous = this.polymer.emulator.activeLaunch;
    if (previous?.state === "closing") await previous.closed;
    try {
      this.polymer.configuration.checkLaunch();
      return true;
    } catch (error) {
      if (!(error instanceof Error) || error.name !== "gameactive") throw error;
      return this.replaceActiveGame((error as Error & { details: GameActive }).details);
    }
  }

  private async replaceActiveGame(conflict: GameActive): Promise<boolean> {
    const show = this.onConflict;
    if (!show || this.confirming) return false;
    this.confirming = true;
    try {
      const approved = await new Promise<boolean>(answer => show({
        title: conflict.prepared ? "Cancel the pending launch?" : "Force close the current game?",
        description: conflict.prepared ? "Another game is waiting to start. Cancel that launch and start this game instead?"
          : "Starting another game will close the current game. Any unsaved progress will be lost.",
        confirm: conflict.prepared ? "Cancel launch" : "Force close",
        answer,
      }));
      return approved && await this.polymer.emulator.closeActive(conflict);
    } finally {
      show(null);
      this.confirming = false;
    }
  }

  async resolve(path: string, emulator?: string, signal?: AbortSignal): Promise<ResolvedGame> {
    const launchable = await this.polymer.library.launchables.find(path);
    if (!launchable) throw new Error("Add this launchable to the library before configuring it");
    if (signal?.aborted) throw signal.reason;
    const draft = await this.polymer.configuration.describe(launchable.id, { emulator });
    if (draft.platform === WII) {
      for (const group of draft.candidates.flatMap(candidate => candidate.groups)) {
        const first = group.ports[0];
        if (group.name === "wii" && first?.layouts.includes(WII_REMOTE)) first.selectedLayout = WII_REMOTE;
      }
    }
    return { launchableId: launchable.id, draft };
  }

  async launch(launchableId: string, game: PackageConfiguration): Promise<LaunchRequest> {
    const emulator = game.candidates.find(item => item.id === game.selectedEmulator) || game.candidates[0];
    if (!emulator) throw new Error(`No emulator is available for ${game.name}`);
    const selection: ConfigurationSelection = {
      emulator: emulator.id,
      groups: emulator.groups.map(group => ({
        name: group.name,
        ports: group.ports.map(port => ({ index: port.index, layout: port.selectedLayout })),
      })),
    };
    const launchable = await this.polymer.library.launchables.find(game.path);
    const library = launchable && await this.polymer.library.games.get(launchable.parentBinaryId ?? launchable.binaryId);
    const discs = (library?.launchables ?? [])
      .filter((disc, index, all) => all.findIndex(other => other.binaryId === disc.binaryId) === index)
      .map(disc => disc.binaryId === launchable?.binaryId ? launchableId : disc.id);
    return this.polymer.configuration.onLaunch(discs.length > 1 ? discs : launchableId, selection,
      event => this.waitForDownload(emulator.id, event.detail),
      this.onConflict && (async event => {
        if (!await this.replaceActiveGame(event.detail)) throw new LaunchCancelled();
      }));
  }

  private async waitForDownload(id: string, { refresh, name, notification }: EmulatorNotReady) {
    const { jobs } = this.polymer;
    const { icon } = notification;
    const report = (job: Job) => {
      const stage = job.kind === "download" ? "downloading" : job.kind === "extract" ? "extracting" : "preparing";
      const percent = job.total ? Math.min(100, Math.floor(100 * (job.completed ?? 0) / job.total)) : null;
      const label = `${DOWNLOAD_STAGES[stage]} ${name}`;
      this.onDownload?.({ id, name, icon, label, stage, percent, notification: job });
    };
    const parents = new Set([refresh, notification.id, notification.parent]);
    const changed = async (event: Event) => {
      const job = (event as CustomEvent<Job>).detail;
      if (!job.parent || job.subject.pluginId !== id) return;
      if (job.kind === "plugin" && parents.has(job.parent)) parents.add(job.id);
      if (job.kind !== "download" && job.kind !== "extract") return;
      if (!parents.has(job.parent)) {
        const parent = await jobs.get(job.parent).catch(() => null);
        if (!parent?.parent || !parents.has(parent.parent)) return;
        parents.add(job.parent);
      }
      report(job);
    };
    jobs.addEventListener("jobchange", changed);
    try {
      report(notification);
      const result = await jobs.wait(refresh);
      if (result.state !== "completed") throw new Error(result.error || `${name} download ${result.state}`);
    } finally {
      parents.clear();
      jobs.removeEventListener("jobchange", changed);
      this.onDownload?.(null);
    }
  }

  /**
   * Launches once every requested surface has a connected tracked-surface element, retrying each
   * frame. Resolves null when cancelled before launch. A request that is not launched is discarded.
   */
  start(request: LaunchRequest, find: (index: number) => HTMLElement | undefined, cancelled: () => boolean): Promise<LaunchInstance | null> {
    return new Promise((resolve, reject) => {
      const attempt = (remaining: number) => requestAnimationFrame(() => {
        if (cancelled()) {
          this.polymer.emulator.discard(request);
          return resolve(null);
        }
        try {
          const surfaces = request.surfaces.map(surface => {
            const attach = find(surface.index);
            if (!attach?.isConnected || attach.localName !== "tracked-surface") throw new Error(`Surface ${surface.index} is not ready`);
            return { ...surface, attach };
          });
          navigator.clearImageMipChains();
          resolve(this.polymer.emulator.launch({ ...request, surfaces } as LaunchOptions));
        } catch (error) {
          if (remaining > 0) attempt(remaining - 1);
          else {
            this.polymer.emulator.discard(request);
            reject(error);
          }
        }
      });
      attempt(ATTACH_FRAMES);
    });
  }

  /** Subscribes to an instance's lifecycle, replaying a state it already reached. */
  watch(instance: LaunchInstance, handlers: LaunchHandlers) {
    void instance.ready.catch(() => {});
    const audio = (event: Event) => handlers.audio((event as CustomEvent<AudioState>).detail);
    const failed = (event: Event) => handlers.finished((event as CustomEvent<Error>).detail?.message || "Game launch failed");
    const closed = () => handlers.finished();
    instance.addEventListener("ready", handlers.ready);
    instance.addEventListener("audioChanged", audio);
    instance.addEventListener("surfacesChanged", handlers.surfaces);
    instance.addEventListener("error", failed);
    instance.addEventListener("closed", closed);
    if (instance.state === "ready") handlers.ready();
    else if (instance.state === "error") handlers.finished(instance.error?.message || "Game launch failed");
    else if (instance.state === "closed") closed();
    return () => {
      instance.removeEventListener("ready", handlers.ready);
      instance.removeEventListener("audioChanged", audio);
      instance.removeEventListener("surfacesChanged", handlers.surfaces);
      instance.removeEventListener("error", failed);
      instance.removeEventListener("closed", closed);
    };
  }
}
