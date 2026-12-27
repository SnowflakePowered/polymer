import type { Job, JobsApi, PluginApi, PluginPackage, PluginPermission } from "./polymer";
import { errorMessage } from "./format";

export class PluginIconCache {
  private static caches = new WeakMap<PluginApi, Map<string, Promise<string | null>>>();

  static load(id: string, api: PluginApi = window.Polymer.plugin): Promise<string | null> {
    let map = PluginIconCache.caches.get(api);
    if (!map) {
      map = new Map();
      PluginIconCache.caches.set(api, map);
    }
    let pending = map.get(id);
    if (!pending) {
      const plugin = api.get(id);
      if (!plugin) return Promise.resolve(null);
      pending = plugin.icon().catch(() => {
        map!.delete(id);
        return null;
      });
      map.set(id, pending);
    }
    return pending;
  }
}

export type PackageProgress = Readonly<{
  id: string;
  stage: "download" | "extract";
  completed: number | null;
  total: number | null;
}>;

export type PackageReview =
  | Readonly<{ kind: "install" | "update"; pkg: PluginPackage; permissions: readonly PluginPermission[] }>
  | Readonly<{ kind: "remove"; pkg: PluginPackage }>
  | Readonly<{ kind: "import"; source: FileSystemFileHandle | FileSystemDirectoryHandle; owner: string | null; permissions: readonly PluginPermission[]; replace: boolean; label: string }>;

export class PluginPackageManager extends EventTarget {
  packages: readonly PluginPackage[] = [];
  loading = true;
  refreshing = false;
  busy: string | null = null;
  progress: PackageProgress | null = null;
  review: PackageReview | null = null;
  private disposed = false;

  constructor(
    private readonly api: PluginApi = window.Polymer.plugin,
    private readonly jobs: JobsApi = window.Polymer.jobs,
  ) {
    super();
  }

  start(): Promise<void> {
    this.api.packages.addEventListener("change", this.onChange);
    return this.load();
  }

  dispose() {
    this.disposed = true;
    this.api.packages.removeEventListener("change", this.onChange);
  }

  dismissReview() {
    this.review = null;
    this.changed();
  }

  async load(): Promise<void> {
    try {
      this.packages = await this.api.packages.list();
    } catch (error) {
      this.failed(error);
    } finally {
      this.loading = false;
      if (!this.disposed) this.changed();
    }
  }

  async refresh(): Promise<void> {
    if (this.refreshing) return;
    this.refreshing = true;
    this.changed();
    try {
      this.packages = await this.api.packages.refresh();
    } catch (error) {
      this.failed(error);
    } finally {
      this.refreshing = false;
      if (!this.disposed) this.changed();
    }
  }

  async requestInstall(pkg: PluginPackage): Promise<void> {
    const permissions = pkg.kind === "plugin"
      ? await this.api.packages.permissions(pkg.id).catch(error => (this.failed(error), null))
      : [];
    if (permissions === null || this.disposed) return;
    if (!permissions.length) return void this.install(pkg);
    this.review = { kind: pkg.installed ? "update" : "install", pkg, permissions };
    this.changed();
  }

  requestRemove(pkg: PluginPackage) {
    this.review = { kind: "remove", pkg };
    this.changed();
  }

  async install(pkg: PluginPackage): Promise<void> {
    this.review = null;
    await this.track(pkg.id, () => this.api.packages.install(pkg.id));
  }

  async remove(pkg: PluginPackage): Promise<void> {
    this.review = null;
    await this.run(pkg.id, () => this.api.packages.remove(pkg.id));
  }

  async updateAll(): Promise<void> {
    await this.run("update-all", () => this.api.packages.update());
  }

  async setAutoUpdate(pkg: PluginPackage, enabled: boolean): Promise<void> {
    try {
      await this.api.packages.setAutoUpdate(pkg.id, enabled);
      await this.load();
    } catch (error) {
      this.failed(error);
    }
  }

  async importLocal(owner: string | null, folder: boolean): Promise<void> {
    let source: FileSystemFileHandle | FileSystemDirectoryHandle;
    try {
      if (folder) source = await showDirectoryPicker();
      else {
        const types = owner
          ? [{ description: "Archive", accept: { "application/zip": [".zip"] } }]
          : [{ description: "Polymer plugin", accept: { "application/octet-stream": [".asar"] } }];
        source = (await showOpenFilePicker({ types }))[0];
      }
    } catch (error) {
      if (!(error instanceof DOMException && error.name === "AbortError")) this.failed(error);
      return;
    }
    const label = source.name;
    const permissions = owner
      ? []
      : await this.api.packages.permissions(source as FileSystemFileHandle).catch(error => (this.failed(error), null));
    if (permissions === null || this.disposed) return;
    if (permissions.length) {
      this.review = { kind: "import", source, owner, permissions, replace: false, label };
      this.changed();
      return;
    }
    await this.commitImport(source, owner, permissions, false, label);
  }

  async confirm(): Promise<void> {
    const pending = this.review;
    if (!pending) return;
    if (pending.kind === "remove") return this.remove(pending.pkg);
    if (pending.kind === "import") {
      this.review = null;
      return this.commitImport(pending.source, pending.owner, pending.permissions, pending.replace, pending.label);
    }
    return this.install(pending.pkg);
  }

  private async commitImport(
    source: FileSystemFileHandle | FileSystemDirectoryHandle,
    owner: string | null,
    permissions: readonly PluginPermission[],
    replace: boolean,
    label: string,
  ) {
    await this.run("import", async () => {
      try {
        if (owner) await this.api.packages.import(owner, source, { replace });
        else await this.api.packages.import(source as FileSystemFileHandle, { replace, allow: permissions });
      } catch (error) {
        if (!replace && errorMessage(error).toLowerCase().includes("already installed")) {
          this.review = { kind: "import", source, owner, permissions, replace: true, label };
          this.changed();
          return;
        }
        throw error;
      }
    });
  }

  private async track(id: string, work: () => Promise<unknown>) {
    const jobChanged = (event: Event) => {
      const job = (event as CustomEvent<Job>).detail;
      if (job.kind !== "download" && job.kind !== "extract") return;
      if (job.state === "running" || job.state === "queued") {
        this.progress = { id, stage: job.kind, completed: job.completed, total: job.total };
      } else if (this.progress?.id === id) {
        this.progress = null;
      }
      this.changed();
    };
    this.jobs.addEventListener("jobchange", jobChanged);
    try {
      await this.run(id, work);
    } finally {
      this.jobs.removeEventListener("jobchange", jobChanged);
      this.progress = null;
      if (!this.disposed) this.changed();
    }
  }

  private async run(id: string, work: () => Promise<unknown>) {
    if (this.busy !== null) return;
    this.busy = id;
    this.changed();
    try {
      await work();
      await this.load();
    } catch (error) {
      this.failed(error);
    } finally {
      this.busy = null;
      if (!this.disposed) this.changed();
    }
  }

  private readonly onChange = () => {
    void this.load();
  };

  private changed() {
    this.dispatchEvent(new Event("change"));
  }

  private failed(error: unknown) {
    this.dispatchEvent(new CustomEvent("error", { detail: error }));
  }
}
