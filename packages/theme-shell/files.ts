import type { OnImportResource, PluginCacheDirectory, Resource } from "polymer:api";
import { importFiles, resources } from "polymer:resources";

const receipt = ".polymer-theme.json";
type Local = Resource & { managed: false };

export class ThemeFiles {
  constructor(
    private markers: string[],
    private index: string,
    private local: (id: string, directory: PluginCacheDirectory) => Promise<Local>,
  ) {}

  static async record(directory: PluginCacheDirectory, { label, category, version }: Resource) {
    const writer = directory.open(receipt, { read: false, write: true }).writable!.getWriter();
    await writer.write(JSON.stringify({ label, category, version }));
    await writer.close();
  }

  async *list(): AsyncGenerator<Resource> {
    for await (const entry of resources) {
      if (entry.kind !== "directory" || entry.name.startsWith(".")) continue;
      const directory = resources.directory(entry.name);
      try {
        const { label, category, version } = JSON.parse(await directory.open(receipt, { read: false }).text());
        if (![label, category, version].every(value => typeof value === "string" && value)) throw new Error("Invalid theme receipt");
        yield { id: entry.name, label, category, version };
      } catch {
        try { yield await this.local(entry.name, directory); }
        catch { continue; }
      }
    }
  }

  readonly import: OnImportResource = async (source, { name, directory }) => {
    const files = await importFiles(source);
    const paths = [...files.keys()].sort((a, b) => a.split("/").length - b.split("/").length);
    const entry = this.markers.map(marker => paths.find(path => path.split("/").at(-1)?.toLowerCase() === marker)).find(Boolean);
    if (!entry) throw new Error("Expected " + this.markers.join(" or ") + " in the selected theme");
    const root = entry.slice(0, entry.lastIndexOf("/") + 1);
    const id = name.toLowerCase().replace(/\.zip$/, "").replace(/-(master|main)$/, "")
      .replace(/[^a-z0-9 _.-]+/g, "-").slice(0, 180).replace(/^[.\s-]+|[.\s-]+$/g, "") || "theme";
    for (const [path, handle] of files) {
      if (!path.startsWith(root)) continue;
      const relative = path.slice(root.length);
      if ([receipt, this.index].includes(relative.toLowerCase())) continue;
      const file = await handle.getFile();
      if (path === entry && !file.size) throw new Error("Empty theme entry point");
      const target = directory.open(path === entry ? relative.toLowerCase() : relative, { read: false, write: true });
      await file.stream().pipeTo(target.writable!);
    }
    return this.local(id, directory);
  };
}
