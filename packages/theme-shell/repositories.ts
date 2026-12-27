import type { PluginCacheDirectory, Resource, ResourceUpdate } from "polymer:api";
import { caches } from "polymer:plugin";
import { download } from "polymer:download";
import { unarchive } from "polymer:unarchive";
import { ThemeFiles } from "pkg:dist/files.ts";

type Row = { url: string; name?: string; author?: string; category: string; images: string[] };
type Repository = { host: string; path: string };
export type Theme = ResourceUpdate<Repository>;

export class Repositories {
  static async request(url: string) {
    const response = await fetch(url);
    if (!response.ok) throw new Error('Theme catalog request failed (' + response.status + ') ' + url);
    return response;
  }

  private static async revision(repo: Repository) {
    const url = repo.host === "github.com"
      ? "https://api.github.com/repos/" + repo.path + "/commits/HEAD"
      : "https://gitlab.com/api/v4/projects/" + encodeURIComponent(repo.path) + "/repository/commits/HEAD";
    const entry = await (await this.request(url)).json();
    const revision = entry.sha ?? entry.id;
    if (!/^[a-f0-9]{40}$/.test(revision)) throw new Error("Invalid theme revision");
    return revision as string;
  }

  static async *updates(installed: readonly Resource[], rows: Row[]) {
    const local = new Map(installed.map(item => [item.id, item]));
    const seen = new Set<string>();
    for (const row of rows) {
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
        label: row.name ?? name, authors: [row.author ?? author], images: row.images,
      } satisfies Theme;
    }
  }

  static async install(theme: Theme, directory: PluginCacheDirectory, markers: string[]) {
    const { source, id, label } = theme;
    const version = theme.version === "HEAD" ? await this.revision(source) : theme.version;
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
    await ThemeFiles.record(directory, { ...theme, version });
  }
}
