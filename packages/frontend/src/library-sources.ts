import type { LibraryApi, LibrarySource, Plugin, PluginApi } from "./polymer";

export const SOURCE_STATES: Readonly<Record<LibrarySource["state"], string>> = {
  watching: "Watching for changes",
  scanning: "Scanning…",
  offline: "Not reachable",
  idle: "Waiting",
};

export class LibrarySourcesController extends EventTarget {
  sources: readonly LibrarySource[] = [];
  migrating: string | null = null;
  readonly migrators: readonly Plugin[];
  private disposed = false;

  constructor(
    private readonly library: LibraryApi = window.Polymer.library,
    plugins: PluginApi = window.Polymer.plugin,
  ) {
    super();
    this.migrators = plugins.list().filter(plugin => plugin.class === "migration");
  }

  start(): Promise<void> {
    this.library.sources.addEventListener("change", this.onSourcesChange);
    return this.refresh();
  }

  dispose() {
    this.disposed = true;
    this.library.sources.removeEventListener("change", this.onSourcesChange);
  }

  async refresh(): Promise<void> {
    try {
      const list = await this.library.sources.list();
      if (this.disposed) return;
      this.sources = list;
      this.changed();
    } catch (error) {
      if (!this.disposed) this.failed(error);
    }
  }

  async add(): Promise<boolean> {
    return this.settle(showDirectoryPicker().then(folder => this.library.sources.add(folder)));
  }

  async remove(id: string): Promise<boolean> {
    return this.settle(this.library.sources.remove(id));
  }

  async scan(id: string): Promise<void> {
    try {
      await this.library.sources.scan(id);
    } catch (error) {
      if (!this.disposed) this.failed(error);
    }
  }

  async migrate(plugin: Plugin): Promise<boolean> {
    if (this.migrating !== null) return false;
    try {
      const folder = await showDirectoryPicker();
      this.migrating = plugin.id;
      this.changed();
      return await this.settle(this.library.migrate(plugin.id, folder));
    } catch (error) {
      if (!(error instanceof DOMException && error.name === "AbortError") && !this.disposed) this.failed(error);
      return false;
    } finally {
      this.migrating = null;
      if (!this.disposed) this.changed();
    }
  }

  private async settle(work: Promise<unknown>): Promise<boolean> {
    try {
      await work;
      const list = await this.library.sources.list();
      if (this.disposed) return false;
      this.sources = list;
      this.changed();
      return true;
    } catch (error) {
      if (!(error instanceof DOMException && error.name === "AbortError") && !this.disposed) this.failed(error);
      return false;
    }
  }

  private readonly onSourcesChange = (event: Event) => {
    this.sources = (event as CustomEvent<readonly LibrarySource[]>).detail;
    this.changed();
  };

  private changed() {
    this.dispatchEvent(new Event("change"));
  }

  private failed(error: unknown) {
    this.dispatchEvent(new CustomEvent("error", { detail: error }));
  }
}
