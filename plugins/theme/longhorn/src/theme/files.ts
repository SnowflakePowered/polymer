import { XmlParser, type XmlNode } from "./xml";

export type InstalledTheme = Readonly<{ id: string; name: string }>;

const INDEX = ".longhorn-index.json";

/** The files of the EmulationStation theme set being rendered, kept in the theme's own storage. */
export class ThemeFiles {
  private static active: InstalledTheme | null = null;
  private static index = new Set<string>();
  private static sources = new Map<string, string>();
  private static documents = new Map<string, XmlNode>();

  static get current() {
    return ThemeFiles.active;
  }

  static unload() {
    ThemeFiles.active = null;
    ThemeFiles.index.clear();
    ThemeFiles.sources.clear();
    ThemeFiles.documents.clear();
  }

  static get root() {
    return "";
  }

  static get esde() {
    return ThemeFiles.index.has("capabilities.xml");
  }

  static async folder() {
    const storage = await navigator.storage.getDirectory();
    return storage.getDirectoryHandle("themes", { create: true });
  }

  static async installed(): Promise<InstalledTheme[]> {
    const themes: InstalledTheme[] = [];
    for await (const [id, handle] of (await ThemeFiles.folder()).entries()) {
      if (handle.kind === "directory") themes.push({ id, name: id });
    }
    return themes.sort((a, b) => a.name.localeCompare(b.name));
  }

  private static async walk(directory: FileSystemDirectoryHandle, prefix = ""): Promise<string[]> {
    const files: string[] = [];
    for await (const [name, handle] of directory.entries()) {
      const path = `${prefix}${name}`;
      if (handle.kind === "directory") files.push(...await ThemeFiles.walk(handle as FileSystemDirectoryHandle, `${path}/`));
      else if (path !== INDEX) files.push(path);
    }
    return files;
  }

  /** Records every file of an installed theme so loading it needs no directory walk. */
  static async reindex(directory: FileSystemDirectoryHandle) {
    const files = await ThemeFiles.walk(directory);
    const writable = await (await directory.getFileHandle(INDEX, { create: true })).createWritable();
    await writable.write(JSON.stringify(files));
    await writable.close();
    return files;
  }

  private static async file(directory: FileSystemDirectoryHandle, path: string) {
    const parts = path.split("/");
    let current = directory;
    for (const part of parts.slice(0, -1)) current = await current.getDirectoryHandle(part);
    return (await current.getFileHandle(parts[parts.length - 1])).getFile();
  }

  static async load(theme: InstalledTheme) {
    const directory = await (await ThemeFiles.folder()).getDirectoryHandle(theme.id);
    const files = await ThemeFiles.file(directory, INDEX)
      .then(async file => JSON.parse(await file.text()) as string[])
      .catch(() => ThemeFiles.reindex(directory));
    const xml = files.filter(file => file.toLowerCase().endsWith(".xml"));
    const sources = await Promise.all(xml.map(async file => [file, await (await ThemeFiles.file(directory, file)).text()] as const));
    ThemeFiles.active = theme;
    ThemeFiles.index = new Set(files);
    ThemeFiles.sources = new Map(sources);
    ThemeFiles.documents.clear();
  }

  private static encode(path: string) {
    return path.split("/").map(encodeURIComponent).join("/");
  }

  static exists(path: string) {
    return ThemeFiles.index.has(path) || path.startsWith("theme:");
  }

  static document(path: string) {
    let document = ThemeFiles.documents.get(path);
    const source = ThemeFiles.sources.get(path);
    if (!document && source !== undefined) {
      document = XmlParser.parse(source);
      ThemeFiles.documents.set(path, document);
    }
    return document;
  }

  static parent(path: string) {
    return path.replace(/\/?[^/]*$/, "");
  }

  static resolve(path: string, relativeTo: string) {
    if (/^[a-z]+:/i.test(path)) return path;
    if (!path.startsWith("./") && !path.startsWith("../") && path !== "." && path !== "..") return ThemeFiles.normalize(path);
    return ThemeFiles.normalize(`${relativeTo}/${path}`);
  }

  static normalize(path: string) {
    const parts: string[] = [];
    for (const part of path.replaceAll("\\", "/").split("/")) {
      if (part === "" || part === ".") continue;
      if (part === "..") parts.pop();
      else parts.push(part);
    }
    return parts.join("/");
  }

  static resource(path: string, themeRoot: string) {
    const name = path.slice(2);
    const themed = ThemeFiles.normalize(`${themeRoot}/resources/${name}`);
    return ThemeFiles.exists(themed) ? themed : `theme:///resources/${name}`;
  }

  static url(path: string) {
    if (/^[a-z]+:/i.test(path)) return path;
    return `theme-data:///themes/${encodeURIComponent(ThemeFiles.active?.id ?? "")}/${ThemeFiles.encode(ThemeFiles.normalize(path))}`;
  }
}
