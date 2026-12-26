import { Unzip, UnzipInflate } from "fflate";
import type { ThemeStorage } from "./themes";

type Entries = Map<string, Uint8Array<ArrayBuffer>>;

const CHUNK = 1 << 20;

/** Installs theme sets from zips and folders into the theme's storage. */
export class ThemeInstaller {
  constructor(private storage: ThemeStorage, private progress: (message: string) => void) {}

  private static themeName(source: string) {
    const stem = source.replace(/\.zip$/i, "").replace(/-(master|main)$/i, "").replace(/^es-theme-/i, "");
    return stem.toLowerCase().replace(/[^a-z0-9 _.-]+/g, "-").slice(0, 180).replace(/^[.\s-]+|[.\s-]+$/g, "") || "theme";
  }

  /** The shallowest folder holding the first marker file found, or throws when there is none. */
  private root(paths: readonly string[]) {
    const shallowest = (file: string) => paths.filter(path => path.toLowerCase() === file || path.toLowerCase().endsWith(`/${file}`))
      .map(path => path.slice(0, -file.length)).sort((a, b) => a.split("/").length - b.split("/").length)[0];
    for (const marker of this.storage.format.markers) {
      const root = shallowest(marker.toLowerCase());
      if (root !== undefined) return root;
    }
    throw new Error(this.storage.format.invalid);
  }

  private async write(name: string, entries: Entries): Promise<string> {
    const root = this.root([...entries.keys()]);
    const themes = await this.storage.folder();
    const existing = (await this.storage.installed()).find(theme => theme.resourceId === name);
    if (existing) await window.Polymer.plugin.updates.remove(existing.id);
    const directory = await themes.getDirectoryHandle(name, { create: true });
    const folders = new Map<string, FileSystemDirectoryHandle>([["", directory]]);
    const folder = async (path: string): Promise<FileSystemDirectoryHandle> => {
      let handle = folders.get(path);
      if (handle) return handle;
      const parent = await folder(path.replace(/\/?[^/]*$/, ""));
      handle = await parent.getDirectoryHandle(path.split("/").pop()!, { create: true });
      folders.set(path, handle);
      return handle;
    };
    const files = [...entries].filter(([path]) => path.startsWith(root) && !path.endsWith("/"));
    for (const [index, [path, bytes]] of files.entries()) {
      const relative = path.slice(root.length);
      if (relative.toLowerCase() === ".polymer-theme.json") continue;
      if (index % 50 === 0) this.progress(`Installing ${name}: ${index} of ${files.length} files`);
      const parent = await folder(relative.replace(/\/?[^/]*$/, ""));
      const writable = await (await parent.getFileHandle(relative.split("/").pop()!, { create: true })).createWritable();
      await writable.write(bytes);
      await writable.close();
    }
    await this.storage.reindex(directory);
    return name;
  }

  async zip(handle: FileSystemFileHandle) {
    const file = await handle.getFile();
    const bytes = new Uint8Array(await file.arrayBuffer());
    const entries: Entries = new Map();
    const unzip = new Unzip(entry => {
      const chunks: Uint8Array[] = [];
      entry.ondata = (error, chunk, final) => {
        if (error) throw error;
        chunks.push(chunk);
        if (final) entries.set(entry.name, ThemeInstaller.join(chunks));
      };
      entry.start();
    });
    unzip.register(UnzipInflate);
    for (let offset = 0; offset < bytes.length; offset += CHUNK) {
      this.progress(`Reading ${file.name}: ${Math.round(offset / bytes.length * 100)}%`);
      unzip.push(bytes.subarray(offset, offset + CHUNK), offset + CHUNK >= bytes.length);
      await new Promise(resolve => setTimeout(resolve));
    }
    return this.write(ThemeInstaller.themeName(file.name), entries);
  }

  /** Installs a theme set shipped with the plugin as `<folder>/<name>.json`, listing its files under `<folder>/<name>/`. */
  async bundled(folder: string, name: string) {
    const base = `${folder}/${name}`;
    const files = await (await fetch(`${base}.json`)).json() as string[];
    const entries: Entries = new Map();
    for (const [index, file] of files.entries()) {
      if (index % 50 === 0) this.progress(`Unpacking ${name}: ${index} of ${files.length} files`);
      entries.set(file, new Uint8Array(await (await fetch(`${base}/${file.split("/").map(encodeURIComponent).join("/")}`)).arrayBuffer()));
    }
    return this.write(name, entries);
  }

  async folder(directory: FileSystemDirectoryHandle) {
    const entries: Entries = new Map();
    const read = async (folder: FileSystemDirectoryHandle, prefix: string) => {
      for await (const [name, handle] of folder.entries()) {
        if (name === ".git") continue;
        if (handle.kind === "directory") await read(handle as FileSystemDirectoryHandle, `${prefix}${name}/`);
        else entries.set(`${prefix}${name}`, new Uint8Array(await (await (handle as FileSystemFileHandle).getFile()).arrayBuffer()));
        if (entries.size % 100 === 0) this.progress(`Reading ${directory.name}: ${entries.size} files`);
      }
    };
    await read(directory, "");
    return this.write(ThemeInstaller.themeName(directory.name), entries);
  }

  private static join(chunks: readonly Uint8Array[]): Uint8Array<ArrayBuffer> {
    const joined = new Uint8Array(chunks.reduce((total, chunk) => total + chunk.length, 0));
    let offset = 0;
    for (const chunk of chunks) {
      joined.set(chunk, offset);
      offset += chunk.length;
    }
    return joined;
  }
}
