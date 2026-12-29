import type { DirectoryEntry, PluginCacheDirectory, ResourceUpdate, UpdateQuery } from "polymer:api";
import { caches } from "polymer:plugin";
import { download } from "polymer:download";
import { unarchive } from "polymer:unarchive";
import { ThemeFiles } from "pkg:dist/files.ts";

type Listing = {
  id: string; name: string; status: string; version: string; dateUpdated: string;
  likes?: number; galleryCount?: number; dateAdded?: string; downloads?: number; featured?: boolean; tags?: string[];
  author?: string; description?: string; assetRefs?: string[]; previewImage?: string;
};
type Asset = Listing & { category: string };
type Pack = Pick<Asset, "id" | "category">;
type Theme = ResourceUpdate<{ id: string; category?: string; packs: Pack[] }>;

class SilkPod {
  static readonly api = "https://silk-pod-api.smokingteargas.workers.dev";
  static readonly categories = new Set(["smart_folders", "icon_overlays", "sounds", "music"]);
  static readonly slug = /^[a-z0-9_-]{1,173}$/;

  static async local(id: string, directory: PluginCacheDirectory) {
    const data = JSON.parse(await directory.open("theme.json", { read: false }).text());
    if (typeof data?.name !== "string" || !data.name.trim()) throw new Error("Missing Cocoon theme name in theme.json");
    const version = typeof data.version === "string" && data.version.trim() || "Local";
    return { id, label: data.name.trim(), category: "Cocoon", version, managed: false } as const;
  }

  static async *themes() {
    const [catalog, library] = await Promise.all([fetch(this.api + "/themes"), fetch(this.api + "/assets")]);
    if (!catalog.ok || !library.ok) throw new Error("Cocoon catalog request failed (" + (!catalog.ok ? catalog.status : library.status) + ")");
    const { themes }: { themes: Listing[] } = await catalog.json();
    const { assets }: { assets: Asset[] } = await library.json();
    const packs = new Map(assets.filter(item => this.approved(item) && this.categories.has(item.category)).map(item => [item.id, item]));
    const seen = new Set<string>();
    for (const [rank, item] of themes.entries()) {
      if (!this.approved(item) || seen.has(item.id)) continue;
      seen.add(item.id);
      const refs = Array.isArray(item.assetRefs) ? [...new Set(item.assetRefs)] : [];
      const dependencies = refs.flatMap(id => packs.get(id) ?? []);
      yield this.listing(item, dependencies, undefined, rank);
    }
    for (const pack of packs.values()) yield this.listing(pack, [], pack.category);
  }

  private static listing(item: Listing, dependencies: Asset[], category?: string, rank?: number) {
    const updated = [item, ...dependencies].map(row => row.dateUpdated).filter(Boolean).sort().at(-1);
    const music = dependencies.filter(pack => pack.category === "music").map(pack => pack.version || "1.0");
    const endpoint = this.api + (category ? "/assets/" : "/themes/") + item.id;
    const images = item.previewImage ? [endpoint + "/preview"] : [];
    for (let i = 1; i <= Math.min(16, item.galleryCount ?? 0); i++) images.push(endpoint + "/gallery/" + i);
    return {
      kind: "resource", id: (category ? "asset-" : "cocoon-") + item.id, label: item.name.trim(), category: "Cocoon",
      version: [item.version, updated, music.length && "Music " + music.join(", ")].filter(Boolean).join(" · ") || "1.0",
      authors: typeof item.author === "string" ? [item.author] : [],
      description: typeof item.description === "string" ? item.description : undefined,
      homepage: "https://cocoon-shell.com/themes/?type=" + (category ? "asset" : "theme") + "&id=" + item.id,
      images,
      metadata: {
        added: item.dateAdded, downloads: item.downloads, likes: item.likes, featured: item.featured,
        tags: item.tags, rank, category, linked: dependencies.map(pack => pack.id),
        features: category ? [category] : ["colour_scheme", ...(item.previewImage ? ["wallpapers"] : []), ...dependencies.map(pack => pack.category)],
      },
      source: { id: item.id, category, packs: dependencies.map(({ id, category }) => ({ id, category })) },
    } satisfies Theme;
  }

  private static approved(item: Listing) {
    return item?.status === "approved" && typeof item.id === "string" && this.slug.test(item.id)
      && typeof item.name === "string" && item.name.trim().length > 0;
  }

  private static async folder(root: DirectoryEntry, name: string) {
    for await (const child of root) {
      if (child.kind === "directory" && child.name === name) return child;
    }
    throw new Error("Missing Cocoon archive folder " + name);
  }

  private static async copy(root: DirectoryEntry, source: PluginCacheDirectory, target: PluginCacheDirectory) {
    for await (const file of root) {
      if (file.name.startsWith(".")) continue;
      if (file.kind === "directory") {
        await this.copy(file, source.directory(file.name), target.directory(file.name));
      } else {
        const output = target.open(file.name, { read: false, write: true });
        await source.open(file.name).readable!.pipeTo(output.writable!);
      }
    }
  }

  static async extract(directory: PluginCacheDirectory, id: string, category?: string) {
    if (!this.slug.test(id) || (category !== undefined && !this.categories.has(category))) throw new Error("Invalid Cocoon package");
    const kind = category ? "assets" : "themes";
    const archive = caches.downloads.open(kind + "-" + id + ".zip", { read: false });
    await download(this.api + "/" + kind + "/" + id + "/download", archive, { transient: true, maxByteLength: 2 * 1024 ** 3 });
    const scratch = caches.downloads.directory("unpack-" + directory.name);
    try {
      await unarchive(archive, scratch);
      const parts = category ? [kind, category, id, category] : [kind, id];
      let root = await this.folder(caches.downloads, scratch.name);
      for (const part of parts) root = await this.folder(root, part);
      const source = scratch.directory(parts.join("/"));
      if (category === "music") {
        const target = directory.directory("music").directory(id);
        await this.copy(root, source, target);
        const pack = scratch.directory(parts.slice(0, -1).join("/"));
        const metadata = await pack.open("metadata.json", { read: false }).text().then(JSON.parse).catch(() => null);
        if (metadata?.settings) {
          const writer = target.open(".silk-music.json", { read: false, write: true }).writable!.getWriter();
          await writer.write(JSON.stringify({ settings: metadata.settings }));
          await writer.close();
        }
      } else await this.copy(root, source, category ? directory.directory(category) : directory);
    } finally {
      await scratch.delete();
    }
  }
}

const files = new ThemeFiles(["theme.json"], ".silk-index.json", SilkPod.local);
export const onImportResource = files.import;
export const onListResources = files.list.bind(files);

export async function* onCheckUpdates(query: UpdateQuery) {
  if (query.kind === "resource") yield* SilkPod.themes();
}

export async function onFetchUpdate(theme: Theme, { directory }: { directory: PluginCacheDirectory }) {
  const { id, packs, category } = theme.source;
  if (theme.id !== (category ? "asset-" : "cocoon-") + id) throw new Error("Invalid Cocoon theme identifier");
  await SilkPod.extract(directory, id, category);
  if (!category) await SilkPod.local(theme.id, directory);
  for (const pack of packs) await SilkPod.extract(directory, pack.id, pack.category);
  await ThemeFiles.record(directory, theme);
}
