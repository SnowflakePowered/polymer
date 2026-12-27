import type { Progress } from "./activity";
import type { Job, PluginPackage } from "@polymer-fe/frontend";

export type Listing = PluginPackage & { metadata: {
  rank?: number; downloads?: number; likes?: number; added?: string; featured?: boolean; tags?: string[];
  category?: string; features?: string[]; linked?: string[];
} | null };

export const features = [
  ["wallpapers", "Wallpaper", "four_point_star"], ["smart_folders", "Smart folder assets", "folder"],
  ["icon_overlays", "Icon overlays", "cursor_place"], ["sounds", "Sounds", "music"],
  ["colour_scheme", "Color scheme", "palette"],
];

export class Catalog {
  private packages = window.Polymer.plugin.packages;
  private revision = 0;
  private items: Listing[] = [];
  private filter = { owner: "silk", category: "Cocoon" };
  featured: Listing[] = [];
  assets = false;
  category = 0;
  query = "";
  filters = new Set<string>();
  favorites = new Set<string>();
  liked = false;
  refreshing = false;
  error = "";

  async load(refresh: boolean) {
    const revision = ++this.revision;
    this.refreshing = refresh;
    try {
      const rows = await (refresh ? this.packages.refresh(this.filter) : this.packages.list(this.filter));
      if (revision !== this.revision) return;
      this.items = rows.filter(row => row.kind === "resource" && row.resourceId && !row.executable) as Listing[];
      const themes = this.items.filter(row => !row.metadata?.category);
      this.featured = themes.filter(row => row.metadata?.featured).sort((a, b) => (a.metadata?.rank ?? 0) - (b.metadata?.rank ?? 0));
      if (!this.featured.length) this.featured = themes.slice(0, 12);
      this.error = "";
    } catch (error) {
      if (revision === this.revision) this.error = String(error);
    } finally {
      if (revision === this.revision) this.refreshing = false;
    }
  }

  find(id: string) { return this.items.find(row => row.id === id); }

  linked(item: Listing) {
    const ids = item.metadata?.linked ?? [];
    return this.items.filter(row => ids.some(id => row.resourceId === "asset-" + id));
  }

  get results() {
    const query = this.query.toLowerCase();
    const rows = this.items.filter(item => {
      if (this.category === 3 && !item.installed || this.category === 4 && !item.updateAvailable) return false;
      if (!!item.metadata?.category !== this.assets || this.liked && !this.favorites.has(item.id)) return false;
      for (const key of this.filters) if (!item.metadata?.features?.includes(key)) return false;
      return !query || [item.name, ...item.authors, ...(item.metadata?.tags ?? [])].join(" ").toLowerCase().includes(query);
    });
    if (this.category === 1) return rows.sort((a, b) => (b.metadata?.added ?? "").localeCompare(a.metadata?.added ?? ""));
    return rows.sort((a, b) => (b.metadata?.downloads ?? 0) - (a.metadata?.downloads ?? 0));
  }
}

export class Downloads extends EventTarget {
  readonly pending = new Map<string, Progress>();
  private queue = Promise.resolve();
  private packages = window.Polymer.plugin.packages;

  constructor(private updated: () => Promise<void>, private notice: (id: string, title: string, message: string, failed?: boolean) => void) {
    super();
  }

  install(item: Listing) {
    if (this.pending.has(item.id)) return;
    this.pending.set(item.id, { message: "Queued" });
    this.dispatchEvent(new Event("change"));
    this.queue = this.queue.then(async () => {
      let root: string | undefined;
      const filenames = new Set([item.resourceId?.replace(/^cocoon-/, "themes-").replace(/^asset-/, "assets-") + ".zip",
        ...(item.metadata?.linked ?? []).map(id => "assets-" + id + ".zip")]);
      const progress = (event: Event) => {
        const job = (event as CustomEvent<Job>).detail;
        if (job.subject.pluginId !== "silk") return;
        if (job.kind === "plugin" && job.title === "Installing " + item.name) root = job.id;
        if ((!root || job.parent !== root && job.id !== root) && !filenames.has(job.title)) return;
        const downloading = job.kind === "download" && job.state !== "completed";
        const message = downloading ? "Downloading" : job.kind === "extract" ? "Extracting" : "Installing";
        this.pending.set(item.id, { message, completed: job.completed, total: job.total });
        this.dispatchEvent(new Event("progress"));
      };
      window.Polymer.jobs.addEventListener("jobchange", progress);
      this.pending.set(item.id, { message: "Preparing…" });
      this.dispatchEvent(new Event("change"));
      try {
        if ((await this.packages.permissions(item.id)).length) throw new Error("Review new permissions in Manage plugins.");
        await this.packages.install(item.id);
        await this.updated();
        this.dispatchEvent(new Event("installed"));
        this.notice(item.id, item.name, item.installed ? "Updated" : "Installed");
      } catch (error) {
        this.notice(item.id, item.name, String(error), true);
      } finally {
        window.Polymer.jobs.removeEventListener("jobchange", progress);
        this.pending.delete(item.id);
        this.dispatchEvent(new Event("change"));
      }
    });
  }
}
