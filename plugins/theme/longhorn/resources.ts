import type { OnImportResource, PluginCacheDirectory, UpdateQuery } from "polymer:api";
import { ThemeFiles } from "pkg:dist/files.ts";
import { Repositories, type Theme } from "pkg:dist/repositories.ts";

const markers = ["capabilities.xml", "theme.xml"];
const files = new ThemeFiles(markers, ".longhorn-index.json", async id => ({
  id, label: id, version: "Local", category: "Local themes", managed: false,
}));
export const onImportResource: OnImportResource = (source, { name, directory }) =>
  files.import(source, { name: name.replace(/^es-theme-/i, ""), directory });
export const onListResources = files.list.bind(files);

export async function* onCheckUpdates(query: UpdateQuery) {
  if (query.kind !== "resource") return;
  const [esdeBase, batoceraBase] = ["https://gitlab.com/es-de/themes/themes-list/-/raw/master/", "https://batocera.org/upgrades/"];
  const [esde, batocera] = await Promise.all([Repositories.request(esdeBase + "themes.json"), Repositories.request(batoceraBase + "themes.json")]);
  const es: { themes: { url: string; name: string; author: string; screenshots: { image: string }[] }[] } = await esde.json();
  const bat: { data: { theme_url: string; theme: string; author: string; screenshot: string }[] } = await batocera.json();
  yield* Repositories.updates(query.installed, [
    ...es.themes.map(row => ({ ...row, category: "ES-DE", images: row.screenshots.map(({ image }) => new URL(image, esdeBase).href) })),
    ...bat.data.map(row => ({
      url: row.theme_url, name: row.theme, author: row.author, category: "Batocera", images: [new URL(row.screenshot, batoceraBase).href],
    })),
  ]);
}

export async function onFetchUpdate(theme: Theme, { directory }: { directory: PluginCacheDirectory }) {
  await Repositories.install(theme, directory, markers);
}
