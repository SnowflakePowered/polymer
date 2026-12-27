import type { FirmwareDescription, ImportedKey, Job, JobsApi, LibraryApi } from "./polymer";

export type PlatformSystemFiles = Readonly<{
  platform: string;
  firmware: readonly FirmwareDescription[];
  keys: readonly ImportedKey[];
}>;

export class SystemFilesController extends EventTarget {
  files: readonly PlatformSystemFiles[] = [];
  private activeImports = new Set<string>();
  private disposed = false;

  constructor(
    private readonly library: LibraryApi = window.Polymer.library,
    private readonly jobs: JobsApi = window.Polymer.jobs,
  ) {
    super();
  }

  get importing(): boolean {
    return this.activeImports.size > 0;
  }

  start(): Promise<void> {
    this.library.addEventListener("contentchange", this.onContentChange);
    this.jobs.addEventListener("jobchange", this.onJobChange);
    return this.refresh();
  }

  dispose() {
    this.disposed = true;
    this.library.removeEventListener("contentchange", this.onContentChange);
    this.jobs.removeEventListener("jobchange", this.onJobChange);
  }

  async refresh(): Promise<void> {
    try {
      const [firmware, keys] = await Promise.all([this.library.firmware.platforms(), this.library.keys.platforms()]);
      const platforms = [...new Set([...firmware, ...keys])].sort();
      const loaded = await Promise.all(platforms.map(async platform => ({
        platform,
        firmware: firmware.includes(platform) ? await this.library.firmware.list(platform) : [],
        keys: keys.includes(platform) ? await this.library.keys.list(platform) : [],
      })));
      if (this.disposed) return;
      this.files = loaded;
      this.changed();
    } catch (error) {
      if (!this.disposed) this.failed(error);
    }
  }

  async importFiles(importer?: (handle: FileSystemFileHandle) => Promise<Job | void>): Promise<void> {
    let handles: FileSystemFileHandle[];
    try {
      handles = await showOpenFilePicker({ multiple: true });
    } catch (error) {
      if (!(error instanceof DOMException && error.name === "AbortError")) this.failed(error);
      return;
    }
    let settled = false;
    for (const handle of handles) {
      try {
        const result = importer ? await importer(handle) : await this.library.import({ path: handle });
        if (result && (result.state === "queued" || result.state === "running")) this.activeImports.add(result.id);
        else settled = true;
      } catch (error) {
        this.failed(error);
      }
    }
    if (settled) await this.refresh();
    else if (!this.disposed) this.changed();
  }

  async removeKey(platform: string, key: ImportedKey): Promise<boolean> {
    try {
      await this.library.keys.remove(platform, key.namespace, key.id);
      await this.refresh();
      return true;
    } catch (error) {
      if (!this.disposed) this.failed(error);
      return false;
    }
  }

  private readonly onContentChange = () => {
    void this.refresh();
  };

  private readonly onJobChange = (event: Event) => {
    const job = (event as CustomEvent<Job>).detail;
    if (job.kind !== "import") return;
    if (this.activeImports.has(job.id)) {
      if (job.state === "queued" || job.state === "running" || job.state === "paused") return;
      this.activeImports.delete(job.id);
      if (job.state === "failed") this.failed(new Error(job.error ?? job.title));
      void this.refresh();
      return;
    }
    if (job.state === "completed") void this.refresh();
  };

  private changed() {
    this.dispatchEvent(new Event("change"));
  }

  private failed(error: unknown) {
    this.dispatchEvent(new CustomEvent("error", { detail: error }));
  }
}
