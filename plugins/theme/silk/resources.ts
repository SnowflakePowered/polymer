import type { DirectoryEntry, PluginCacheDirectory, ResourceUpdate, UpdateQuery } from "polymer:api";
import { caches } from "polymer:plugin";
import { download } from "polymer:download";
import { unarchive } from "polymer:unarchive";
import { ThemeFiles } from "pkg:dist/files.ts";

type Listing = {
  id: string; name: string; status: string; version: string; dateUpdated: string;
  author?: string; description?: string; assetRefs?: string[]; previewImage?: string;
};
type Asset = Listing & { category: string };
type Pack = Pick<Asset, "id" | "category">;
type Theme = ResourceUpdate<{ id: string; packs: Pack[] }>;

class SilkPod {
  static readonly api = "https://silk-pod-api.smokingteargas.workers.dev";
  static readonly categories = new Set(["smart_folders", "icon_overlays", "sounds"]);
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
    for (const item of themes) {
      if (!this.approved(item) || seen.has(item.id)) continue;
      seen.add(item.id);
      const refs = Array.isArray(item.assetRefs) ? [...new Set(item.assetRefs)] : [];
      const dependencies = refs.flatMap(id => packs.get(id) ?? []);
      const updated = [item, ...dependencies].map(row => row.dateUpdated).filter(Boolean).sort().at(-1);
      yield {
        kind: "resource", id: "cocoon-" + item.id, label: item.name.trim(), category: "Cocoon",
        version: [item.version, updated].filter(Boolean).join(" · ") || "1.0",
        authors: typeof item.author === "string" ? [item.author] : [],
        description: typeof item.description === "string" ? item.description : undefined,
        homepage: "https://cocoon-shell.com/themes/?type=theme&id=" + item.id,
        images: item.previewImage ? [this.api + "/themes/" + item.id + "/preview"] : [],
        source: { id: item.id, packs: dependencies.map(({ id, category }) => ({ id, category })) },
      } satisfies Theme;
    }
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
    await download(this.api + "/" + kind + "/" + id + "/download", archive, { maxByteLength: 2 * 1024 ** 3 });
    const scratch = caches.downloads.directory("unpack-" + directory.name);
    try {
      await unarchive(archive, scratch);
      const parts = category ? [kind, category, id, category] : [kind, id];
      let root = await this.folder(caches.downloads, scratch.name);
      for (const part of parts) root = await this.folder(root, part);
      await this.copy(root, scratch.directory(parts.join("/")), category ? directory.directory(category) : directory);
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
  const { id, packs } = theme.source;
  if (theme.id !== "cocoon-" + id) throw new Error("Invalid Cocoon theme identifier");
  await SilkPod.extract(directory, id);
  await SilkPod.local(theme.id, directory);
  for (const pack of packs) await SilkPod.extract(directory, pack.id, pack.category);
  await ThemeFiles.record(directory, theme);
}
