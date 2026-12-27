import type { ConsoleStorageApi, ConsoleStorageVolume, DepotType, Job, JobsApi, StorageInspection, StorageRemovalPlan } from "./polymer";
import { JobRegistry } from "./jobs";

export const DEPOTS: Readonly<Record<DepotType, string>> = {
  system: "System title",
  app: "Application",
  appcontent: "Downloadable content",
  appupdate: "Update",
};

export class NandStorageController extends EventTarget {
  volumes: readonly ConsoleStorageVolume[] | null = null;
  bootstrappable: readonly string[] = [];
  installs: readonly Job[] = [];
  busy = false;
  private inspections = new Map<string, StorageInspection>();
  private disposed = false;
  private loaded?: Promise<void>;

  constructor(
    private readonly storage: ConsoleStorageApi = window.Polymer.consolestorage,
    private readonly jobs: JobsApi = window.Polymer.jobs,
  ) {
    super();
  }

  start(): Promise<void> {
    this.jobs.addEventListener("jobchange", this.jobChanged);
    this.loaded = this.refresh();
    return this.loaded;
  }

  dispose() {
    this.disposed = true;
    this.jobs.removeEventListener("jobchange", this.jobChanged);
  }

  get ready(): Promise<void> {
    return this.loaded ?? Promise.resolve();
  }

  platforms(): string[] {
    return [...new Set([
      ...(this.volumes ?? []).map(volume => volume.platform),
      ...this.installs.flatMap(job => job.subject.platform ?? []),
    ])];
  }

  volume(platform: string): ConsoleStorageVolume | undefined {
    return this.volumes?.find(item => item.platform === platform);
  }

  inspection(volumeId: string): StorageInspection | undefined {
    return this.inspections.get(volumeId);
  }

  canBootstrap(platform: string): boolean {
    return this.bootstrappable.includes(platform);
  }

  installsFor(platform: string, volumeId?: string): Job[] {
    return this.installs.filter(job => job.subject.platform === platform || (volumeId !== undefined && job.subject.storage === volumeId));
  }

  async refresh(): Promise<void> {
    try {
      const [volumes, platforms, jobs] = await Promise.all([
        this.storage.Storage.list({ kind: "nand" }),
        this.storage.platforms(),
        this.jobs.list(),
      ]);
      if (this.disposed) return;
      this.volumes = volumes;
      this.bootstrappable = platforms.map(item => item.platform);
      this.installs = jobs.filter(JobRegistry.installing);
      this.changed();
    } catch (error) {
      if (!this.disposed) this.failed(error);
    }
  }

  async inspect(volume: ConsoleStorageVolume): Promise<StorageInspection | undefined> {
    try {
      const result = await volume.inspect();
      if (this.disposed) return undefined;
      this.inspections.set(volume.id, result);
      this.changed();
      return result;
    } catch (error) {
      if (!this.disposed) this.failed(error);
      return undefined;
    }
  }

  async bootstrap(volume: ConsoleStorageVolume): Promise<StorageInspection | undefined> {
    return this.mutate(async () => {
      const result = await volume.bootstrap();
      this.inspections.set(volume.id, result);
      return result;
    });
  }

  async recover(volume: ConsoleStorageVolume): Promise<StorageInspection | undefined> {
    return this.mutate(async () => {
      const result = await volume.recover();
      this.inspections.set(volume.id, result);
      return result;
    });
  }

  async planRemoval(volume: ConsoleStorageVolume, ids: string[]): Promise<StorageRemovalPlan | undefined> {
    try {
      return await volume.artifacts.planRemoval(ids);
    } catch (error) {
      if (!this.disposed) this.failed(error);
      return undefined;
    }
  }

  async uninstall(volume: ConsoleStorageVolume, plan: StorageRemovalPlan): Promise<boolean> {
    const ok = await this.mutate(async () => {
      await volume.artifacts.uninstall(plan);
      this.inspections.set(volume.id, await volume.inspect());
      return true;
    });
    return ok === true;
  }

  static async artifactBanner(path: string, storage: ConsoleStorageApi = window.Polymer.consolestorage): Promise<string | undefined> {
    const [, volumeId, title] = /^artifact:\/\/[^/]+\/([^/]+)\/(.+)$/.exec(path) ?? [];
    if (!title) return undefined;
    const volume = (await storage.Storage.list({ kind: "nand" })).find(item => item.id === volumeId);
    const artifact = (await volume?.artifacts.list())?.find(item => item.id === title);
    return artifact?.icons.find(icon => /^data:application\/x-(3ds|wii)-banner/.test(icon));
  }

  private async mutate<T>(work: () => Promise<T>): Promise<T | undefined> {
    if (this.busy) return undefined;
    this.busy = true;
    this.changed();
    try {
      return await work();
    } catch (error) {
      if (!this.disposed) this.failed(error);
      return undefined;
    } finally {
      this.busy = false;
      if (!this.disposed) this.changed();
    }
  }

  private readonly jobChanged = (event: Event) => {
    const job = (event as CustomEvent<Job>).detail;
    if (job.kind !== "install") return;
    this.installs = [...this.installs.filter(item => item.id !== job.id), ...(JobRegistry.installing(job) ? [job] : [])];
    this.changed();
    if (!JobRegistry.installing(job)) void this.reloadVolumes();
  };

  private async reloadVolumes() {
    try {
      const volumes = await this.storage.Storage.list({ kind: "nand" });
      if (this.disposed) return;
      this.volumes = volumes;
      await Promise.all(volumes.filter(volume => this.inspections.has(volume.id)).map(async volume => {
        const result = await volume.inspect();
        if (!this.disposed) this.inspections.set(volume.id, result);
      }));
      if (!this.disposed) this.changed();
    } catch (error) {
      if (!this.disposed) this.failed(error);
    }
  }

  private changed() {
    this.dispatchEvent(new Event("change"));
  }

  private failed(error: unknown) {
    this.dispatchEvent(new CustomEvent("error", { detail: error }));
  }
}
