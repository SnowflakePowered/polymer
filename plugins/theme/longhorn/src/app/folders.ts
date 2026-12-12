import type { LibrarySource, Plugin } from "@polymer-fe/frontend";
import type { MenuEntry, MenuPage } from "../render/menu";

const STATES: Record<LibrarySource["state"], string> = { watching: "Watching for changes", scanning: "Scanning…", offline: "Not reachable", idle: "Waiting" };

export type FolderHost = Readonly<{
  refresh(): void;
  failed(title: string, error: unknown): void;
}>;

export class FolderMenu {
  private sources = window.Polymer.library.sources;
  private list: readonly LibrarySource[] = [];
  private migrating: string | null = null;

  constructor(private host: FolderHost) {
    void this.load();
  }

  private async load() {
    try {
      this.list = await this.sources.list();
    } catch (error) {
      this.host.failed("Library folders", error);
    }
    this.host.refresh();
  }

  private async run(title: string, work: () => Promise<unknown>) {
    try {
      await work();
    } catch (error) {
      if (!(error instanceof DOMException && error.name === "AbortError")) this.host.failed(title, error);
    }
    await this.load();
  }

  private migrate(plugin: Plugin) {
    if (this.migrating) return;
    void this.run(`Import from ${plugin.name}`, async () => {
      const folder = await showDirectoryPicker();
      this.migrating = plugin.name;
      this.host.refresh();
      try {
        await window.Polymer.library.migrate(plugin.id, folder);
      } finally {
        this.migrating = null;
      }
    });
  }

  private sourcePage(id: string): MenuPage {
    const menu = this;
    return {
      get title() { return menu.list.find(source => source.id === id)?.root ?? "Library folder"; },
      get text() {
        const source = menu.list.find(source => source.id === id);
        return source ? STATES[source.state] : "Removed from the library. No files were deleted.";
      },
      get entries(): MenuEntry[] {
        if (!menu.list.some(source => source.id === id)) return [];
        return [
          { kind: "action", label: "Rescan", run: () => void menu.run("Rescan", () => menu.sources.scan(id)) },
          { kind: "action", label: "Remove", run: () => void menu.run("Remove folder", () => menu.sources.remove(id)) },
        ];
      },
    };
  }

  page(): MenuPage {
    const menu = this;
    const migrators = window.Polymer.plugin.list().filter(plugin => plugin.class === "migration");
    return {
      title: "Library folders",
      get text() { return menu.migrating ? `Importing from ${menu.migrating}…` : undefined; },
      get entries(): MenuEntry[] {
        return [
          { kind: "action", label: "Add folder", run: () => void menu.run("Add folder", async () => menu.sources.add(await showDirectoryPicker())) },
          ...migrators.map((plugin): MenuEntry => ({ kind: "action", label: `Import from ${plugin.name}`, run: () => menu.migrate(plugin) })),
          ...menu.list.map((source): MenuEntry => ({ kind: "submenu", label: source.root, open: () => menu.sourcePage(source.id) })),
        ];
      },
    };
  }
}
