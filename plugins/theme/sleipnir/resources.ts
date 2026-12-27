import type { PluginCacheDirectory, UpdateQuery } from "polymer:api";
import { ThemeFiles } from "pkg:dist/files.ts";
import { Repositories, type Theme } from "pkg:dist/repositories.ts";

const markers = ["theme.qml"];
const files = new ThemeFiles(markers, ".sleipnir-index.json", async id => ({
  id, label: id, version: "Local", category: "Pegasus", managed: false,
}));
export const onImportResource = files.import;
export const onListResources = files.list.bind(files);

class Pegasus {
  static async screenshots(repository: string) {
    const base = repository.replace("https://github.com/", "https://raw.githubusercontent.com/").replace(/(\.git)?\/?$/, "/HEAD/");
    try {
      const config = await (await Repositories.request(base + "theme.cfg")).text();
      const paths = /^assets\.screenshots:(.*(?:\r?\n[ \t]+.*)*)/m.exec(config)?.[1] ?? "";
      return paths.split("\n").map(path => path.trim()).filter(Boolean).map(path => new URL(path, base).href);
    } catch {
      return [];
    }
  }
}

export async function* onCheckUpdates(query: UpdateQuery) {
  if (query.kind !== "resource") return;
  const file = await Repositories.request("https://raw.githubusercontent.com/mmatyas/pegasus-theme-gallery-db/master/repos.txt");
  const urls = (await file.text()).split(/\r?\n/).map(url => url.trim()).filter(Boolean);
  const rows = await Promise.all(urls.map(async url => ({ url, category: "Pegasus", images: await Pegasus.screenshots(url) })));
  yield* Repositories.updates(query.installed, rows);
}

export async function onFetchUpdate(theme: Theme, { directory }: { directory: PluginCacheDirectory }) {
  await Repositories.install(theme, directory, markers);
}
