import type { OnImportResource, PluginCacheDirectory, Resource, ResourceUpdate, UpdateQuery } from "polymer:api";
import { caches, manifest } from "polymer:plugin";
import { importFiles, resources } from "polymer:resources";
import { download } from "polymer:download";
import { unarchive } from "polymer:unarchive";

const pegasus = manifest.plugin.id === "sleipnir";
const markers = pegasus ? ["theme.qml"] : ["capabilities.xml", "theme.xml"];
const receipt = ".polymer-theme.json";
type Repository = { host: string; path: string };
type Theme = ResourceUpdate<Repository>;

class Catalog {
  static async request(url: string) {
    const response = await fetch(url);
    if (!response.ok) throw new Error('Theme catalog request failed (' + response.status + ') ' + url);
    return response;
  }

  static async revision(repo: Repository) {
    const url = repo.host === "github.com"
      ? "https://api.github.com/repos/" + repo.path + "/commits/HEAD"
      : "https://gitlab.com/api/v4/projects/" + encodeURIComponent(repo.path) + "/repository/commits/HEAD";
    const entry = await (await this.request(url)).json();
    const revision = entry.sha ?? entry.id;
    if (!/^[a-f0-9]{40}$/.test(revision)) throw new Error("Invalid theme revision");
    return revision as string;
  }

  static async list(): Promise<{ url: string; name?: string; author?: string; category: string }[]> {
    if (pegasus) {
      const file = await this.request("https://raw.githubusercontent.com/mmatyas/pegasus-theme-gallery-db/master/repos.txt");
      return (await file.text()).split(/\r?\n/).map(url => ({ url: url.trim(), category: "Pegasus" }));
    }
    const [esde, batocera] = await Promise.all([
      this.request("https://gitlab.com/es-de/themes/themes-list/-/raw/master/themes.json"),
      this.request("https://batocera.org/upgrades/themes.json"),
    ]);
    const es: { themes: { url: string; name: string; author: string }[] } = await esde.json();
    const bat: { data: { theme_url: string; theme: string; author: string }[] } = await batocera.json();
    return [
      ...es.themes.map(row => ({ ...row, category: "ES-DE" })),
      ...bat.data.map(row => ({ url: row.theme_url, name: row.theme, author: row.author, category: "Batocera" })),
    ];
  }

  static async *updates(installed: readonly Resource[]) {
    const local = new Map(installed.map(item => [item.id, item]));
    const seen = new Set<string>();
    for (const row of await this.list()) {
      const match = /^https:\/\/(github\.com|gitlab\.com)\/([\w.-]+\/[\w.-]+?)\/?$/.exec(row.url.replace(/\.git$/, ""));
      if (!match) continue;
      const source = { host: match[1], path: match[2] };
      const [author, name] = source.path.split("/");
      const id = (row.category + "-" + author + "-" + name).toLowerCase();
      if (seen.has(id)) continue;
      seen.add(id);
      const previous = local.get(id);
      let version = "HEAD";
      if (previous) {
        try { version = await this.revision(source); }
        catch { version = previous.version; }
      }
      yield {
        kind: "resource", id, version, source, updateAvailable: previous ? undefined : false, category: row.category, homepage: row.url,
        label: row.name ?? name, authors: [row.author ?? author],
      } satisfies Theme;
    }
  }
}

export async function* onListResources(): AsyncGenerator<Resource> {
  for await (const entry of resources) {
    if (entry.kind !== "directory" || entry.name.startsWith(".")) continue;
    const directory = resources.directory(entry.name);
    try {
      const metadata = JSON.parse(await directory.open(receipt, { read: false }).text());
      const { label, category, version } = metadata;
      if (![label, category, version].every(value => typeof value === "string" && value)) throw new Error("Invalid theme receipt");
      yield { id: entry.name, label, category, version };
    } catch {
      yield { id: entry.name, label: entry.name, version: "Local", category: pegasus ? "Pegasus" : "Local themes", managed: false };
    }
  }
}

export async function* onCheckUpdates(query: UpdateQuery) {
  if (query.kind === "resource") yield* Catalog.updates(query.installed);
}

export async function onFetchUpdate(theme: Theme, { directory }: { directory: PluginCacheDirectory }) {
  const { source, id, label, category } = theme;
  const version = theme.version === "HEAD" ? await Catalog.revision(source) : theme.version;
  const url = source.host === "github.com"
    ? "https://codeload.github.com/" + source.path + "/zip/" + version
    : "https://gitlab.com/" + source.path + "/-/archive/" + version + "/theme.zip";
  const archive = caches.downloads.open(id + ".zip", { read: false });
  await download(url, archive, { maxByteLength: 2 * 1024 ** 3 });
  await unarchive(archive, directory, { stripRoot: true });
  const valid = markers.some(name => {
    try { return directory.open(name, { read: false }).size > 0; } catch { return false; }
  });
  if (!valid) throw new Error("Missing theme entry point in " + label);
  const writer = directory.open(receipt, { read: false, write: true }).writable!.getWriter();
  await writer.write(JSON.stringify({ label, category, version }));
  await writer.close();
}

export const onImportResource: OnImportResource = async (source, { name, directory }) => {
  const files = await importFiles(source);
  const paths = [...files.keys()].sort((a, b) => a.split("/").length - b.split("/").length);
  const entry = markers.map(marker => paths.find(path => path.split("/").at(-1)?.toLowerCase() === marker)).find(Boolean);
  if (!entry) throw new Error("Expected " + markers.join(" or ") + " in the selected theme");
  const root = entry.slice(0, entry.lastIndexOf("/") + 1);
  const id = name.toLowerCase().replace(/\.zip$/, "").replace(/-(master|main)$/, "").replace(/^es-theme-/, "")
    .replace(/[^a-z0-9 _.-]+/g, "-").slice(0, 180).replace(/^[.\s-]+|[.\s-]+$/g, "") || "theme";
  for (const [path, handle] of files) {
    if (!path.startsWith(root)) continue;
    const relative = path.slice(root.length);
    if ([receipt, ".longhorn-index.json", ".sleipnir-index.json"].includes(relative.toLowerCase())) continue;
    const file = await handle.getFile();
    if (path === entry && !file.size) throw new Error("Empty theme entry point");
    const target = directory.open(path === entry ? relative.toLowerCase() : relative, { read: false, write: true });
    await file.stream().pipeTo(target.writable!);
  }
  return { id, label: id, version: "Local", category: pegasus ? "Pegasus" : "Local themes", managed: false };
};
