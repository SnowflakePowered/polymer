import type { PluginCacheDirectory, ResourceUpdate, UpdateQuery } from "polymer:api";
import { caches } from "polymer:plugin";
import { secrets } from "polymer:secrets";
import { download } from "polymer:download";
import { unarchive } from "polymer:unarchive";
import { XmlParser } from "pkg:dist/src/xml.ts";
import { format, VitaManifest } from "pkg:dist/manifest.ts";
import { ThemeFiles } from "pkg:dist/files.ts";

type Entry = {
  id: string; uid: string; hash: string; title: string; version: string; author: string; description: string;
  home_preview: string; lockscreen_preview: string; downloads: string;
};
type Theme = ResourceUpdate<{ uid: string; hash: string }>;
const origin = "https://psvt.ovh";
const category = "PS Vita themes";

class VitaThemes {
  static async local(id: string, directory: PluginCacheDirectory) {
    const file = directory.open("theme.xml", { read: false });
    if (file.size > 1024 * 1024) throw new Error("Vita theme manifest is too large.");
    const manifest = new VitaManifest(await file.text(), XmlParser.parse);
    return { id, label: manifest.label || id, version: manifest.version || "Local", category, managed: false } as const;
  }

  static async *catalogue() {
    const key = (await secrets.get("psvt"))?.apikey;
    if (!key) throw new Error("Polymer could not get the PSVT catalogue key. Check your connection and the Orbis signature.");
    const response = await fetch(origin + "/json.php?apikey=" + encodeURIComponent(key))
      .catch(() => { throw new Error("Could not reach the PSVT catalogue."); });
    if (!response.ok) {
      if (response.status === 401 || response.status === 403) await secrets.invalidate("psvt");
      throw new Error("PSVT catalogue request failed (" + response.status + ")");
    }
    const data: Entry[] = await response.json();
    if (!Array.isArray(data)) {
      await secrets.invalidate("psvt");
      throw new Error("PSVT rejected the catalogue key. Refresh to request a new one.");
    }
    const seen = new Set<string>();
    for (const row of data.sort((a, b) => Number(b.id) - Number(a.id))) {
      const { uid, hash } = row;
      if (!/^\d{1,20}$/.test(uid) || !/^[a-f0-9]{40}$/.test(hash) || !row.title?.trim() || seen.has(uid)) continue;
      seen.add(uid);
      const images = [row.home_preview, row.lockscreen_preview].filter(url => /^https?:\/\/psvt\.ovh\/i\/[a-z0-9]+$/i.test(url))
        .map(url => url.replace(/^http:/, "https:"));
      yield {
        kind: "resource", category, id: "psvt-" + uid, label: row.title.trim(), version: row.version + " · " + row.id,
        authors: row.author ? [row.author] : [], description: row.description, images, source: { uid, hash },
        metadata: { downloads: Number(row.downloads), revision: row.id },
      } satisfies Theme;
    }
  }
}

const files = new ThemeFiles(format.preload, format.index, VitaThemes.local);
export const onImportResource = files.import;
export const onListResources = files.list.bind(files);

export async function* onCheckUpdates(query: UpdateQuery) {
  if (query.kind === "resource") yield* VitaThemes.catalogue();
}

export async function onFetchUpdate(theme: Theme, { directory }: { directory: PluginCacheDirectory }) {
  const { uid, hash } = theme.source;
  if (!/^\d{1,20}$/.test(uid) || !/^[a-f0-9]{40}$/.test(hash) || theme.id !== "psvt-" + uid) throw new Error("Invalid PSVT theme");
  const archive = caches.downloads.open(hash + ".zip", { read: false });
  await download(origin + "/download.php?id=" + hash, archive, { transient: true, maxByteLength: 128 * 1024 ** 2 });
  await unarchive(archive, directory, { stripRoot: true });
  await VitaThemes.local(theme.id, directory);
  await ThemeFiles.record(directory, theme);
}
