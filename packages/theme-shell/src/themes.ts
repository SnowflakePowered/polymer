export type InstalledTheme = Readonly<{ id: string; resourceId: string; name: string }>;

export type ThemeFormat = Readonly<{
  owner: string;
  builtIn?: string;
  index: string;
  preload: readonly string[];
  artwork?: (path: string) => string | undefined;
}>;

/** The files of the theme set being rendered, kept in the theme's own storage under `<id>/`. */
export class ThemeStorage {
  private active: InstalledTheme | null = null;
  private index = new Set<string>();
  private sources = new Map<string, string>();

  constructor(readonly format: ThemeFormat) {}

  get current() {
    return this.active;
  }

  unload() {
    this.active = null;
    this.index.clear();
    this.sources.clear();
  }

  async folder() {
    return navigator.storage.getDirectory();
  }

  async installed(): Promise<InstalledTheme[]> {
    const rows = await window.Polymer.plugin.packages.list({ owner: this.format.owner });
    return rows.flatMap(({ id, resourceId, name, installed }) =>
      installed !== null && resourceId !== null ? [{ id, resourceId, name }] : []
    ).sort((a, b) => a.name.localeCompare(b.name));
  }

  private async walk(directory: FileSystemDirectoryHandle, prefix = ""): Promise<string[]> {
    const files: string[] = [];
    for await (const [name, handle] of directory.entries()) {
      const path = `${prefix}${name}`;
      if (handle.kind === "directory") files.push(...await this.walk(handle as FileSystemDirectoryHandle, `${path}/`));
      else if (path !== this.format.index) files.push(path);
    }
    return files;
  }

  /** Records every file of an installed theme so loading it needs no directory walk. */
  async reindex(directory: FileSystemDirectoryHandle) {
    const files = await this.walk(directory);
    const writable = await (await directory.getFileHandle(this.format.index, { create: true })).createWritable();
    await writable.write(JSON.stringify(files));
    await writable.close();
    return files;
  }

  private async file(directory: FileSystemDirectoryHandle, path: string) {
    const parts = path.split("/");
    let current = directory;
    for (const part of parts.slice(0, -1)) current = await current.getDirectoryHandle(part);
    return (await current.getFileHandle(parts[parts.length - 1])).getFile();
  }

  async load(theme: InstalledTheme) {
    const directory = await (await this.folder()).getDirectoryHandle(theme.resourceId);
    const files = await this.file(directory, this.format.index)
      .then(async file => JSON.parse(await file.text()) as string[])
      .catch(() => this.reindex(directory));
    const text = files.filter(file => this.format.preload.some(suffix => file.toLowerCase().endsWith(suffix)));
    const sources = await Promise.all(text.map(async file => [file, await (await this.file(directory, file)).text()] as const));
    this.active = theme;
    this.index = new Set(files);
    this.sources = new Map(sources);
  }

  source(path: string) {
    return this.sources.get(path);
  }

  paths() {
    return this.index.values();
  }

  exists(path: string) {
    const file = this.normalize(path);
    return path.startsWith("theme:") || this.index.has(file) || !!this.format.artwork?.(file);
  }

  parent(path: string) {
    return path.replace(/\/?[^/]*$/, "");
  }

  resolve(path: string, relativeTo: string) {
    if (/^[a-z]+:/i.test(path)) return path;
    if (!path.startsWith("./") && !path.startsWith("../") && path !== "." && path !== "..") return this.normalize(path);
    return this.normalize(`${relativeTo}/${path}`);
  }

  normalize(path: string) {
    const parts: string[] = [];
    for (const part of path.replaceAll("\\", "/").split("/")) {
      if (part === "" || part === ".") continue;
      if (part === "..") parts.pop();
      else parts.push(part);
    }
    return parts.join("/");
  }

  url(path: string) {
    if (/^[a-z]+:/i.test(path)) return path;
    const normalized = this.normalize(path);
    if (!this.index.has(normalized)) {
      const fallback = this.format.artwork?.(normalized);
      if (fallback !== undefined) return fallback;
    }
    const file = normalized.split("/").map(encodeURIComponent).join("/");
    return `theme-data:///${encodeURIComponent(this.active?.resourceId ?? "")}/${file}`;
  }
}
