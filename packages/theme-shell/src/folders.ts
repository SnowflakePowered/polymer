import { LibrarySourcesController, SOURCE_STATES } from "@polymer-fe/frontend/library-sources";
import type { MenuEntry, MenuPage } from "./menu";

export type FolderHost = Readonly<{
  refresh(): void;
  failed(title: string, error: unknown): void;
}>;

export class FolderMenu {
  private readonly controller = new LibrarySourcesController();
  private lastTitle = "Library folders";

  constructor(private host: FolderHost) {
    this.controller.addEventListener("change", this.changed);
    this.controller.addEventListener("error", this.errored);
    void this.controller.start();
  }

  private readonly changed = () => this.host.refresh();
  private readonly errored = (event: Event) => this.host.failed(this.lastTitle, (event as CustomEvent<unknown>).detail);

  private stop() {
    this.controller.removeEventListener("change", this.changed);
    this.controller.removeEventListener("error", this.errored);
    this.controller.dispose();
  }

  private sourcePage(id: string): MenuPage {
    const menu = this;
    return {
      get title() { return menu.controller.sources.find(source => source.id === id)?.root ?? "Library folder"; },
      get text() {
        const source = menu.controller.sources.find(source => source.id === id);
        return source ? SOURCE_STATES[source.state] : "Removed from the library. No files were deleted.";
      },
      get entries(): MenuEntry[] {
        if (!menu.controller.sources.some(source => source.id === id)) return [];
        return [
          { kind: "action", label: "Rescan", run: () => { menu.lastTitle = "Rescan"; void menu.controller.scan(id); } },
          { kind: "action", label: "Remove", run: () => { menu.lastTitle = "Remove folder"; void menu.controller.remove(id); } },
        ];
      },
    };
  }

  page(): MenuPage {
    const menu = this;
    return {
      title: "Library folders",
      closed: () => menu.stop(),
      get text() {
        const active = menu.controller.migrating;
        const name = active && menu.controller.migrators.find(plugin => plugin.id === active)?.name;
        return name ? `Importing from ${name}…` : undefined;
      },
      get entries(): MenuEntry[] {
        return [
          { kind: "action", label: "Add folder", run: () => { menu.lastTitle = "Add folder"; void menu.controller.add(); } },
          ...menu.controller.migrators.map((plugin): MenuEntry => ({
            kind: "action",
            label: `Import from ${plugin.name}`,
            run: () => { menu.lastTitle = `Import from ${plugin.name}`; void menu.controller.migrate(plugin); },
          })),
          ...menu.controller.sources.map((source): MenuEntry => ({ kind: "submenu", label: source.root, open: () => menu.sourcePage(source.id) })),
        ];
      },
    };
  }
}
