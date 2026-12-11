import type { Discovery, OnDiscover } from "polymer:api";

type Play = Readonly<{ time: number, last: number, count: number }>;
type Entry = { log: string, metadata: Record<string, string | number | boolean> };
type Item = Readonly<{ path?: string, label?: string }>;
type Playlist = Readonly<{ items?: readonly Item[], scan_content_dir?: string }>;

const MEDIA = /^content_(image|music|video)_history\.lpl$/;
const ARCHIVE = /\.(7z|zip|zst|apk|rar|bz2)#/i;
const HOMES = [
  ".config/retroarch",
  "Library/Application Support/RetroArch",
  ".var/app/org.libretro.RetroArch/config/retroarch",
  "snap/retroarch/current/.config/retroarch",
];
const ZERO: Play = { time: 0, last: 0, count: 0 };

class RetroArch {
  readonly #files = new Map<string, Entry>();
  readonly #folders = new Set<string>();

  readonly #root: FileSystemDirectoryHandle;
  readonly #config: ReadonlyMap<string, string>;
  readonly #home: string | undefined;

  private constructor(root: FileSystemDirectoryHandle, config: ReadonlyMap<string, string>, home: string | undefined) {
    this.#root = root;
    this.#config = config;
    this.#home = home;
  }

  static async open(root: FileSystemDirectoryHandle) {
    const text = await RetroArch.text(root, "retroarch.cfg") ?? "";
    const config = new Map(Array.from(text.matchAll(/^\s*(\w+)\s*=\s*"([^"]*)"/gm), match => [match[1], match[2]] as const));
    const values = Array.from(config.values(), value => value.replaceAll("\\", "/"));
    return new RetroArch(root, config, HOMES.find(home => values.some(value => value.startsWith(`~/${home}/`))));
  }

  static text(dir: FileSystemDirectoryHandle, name: string) {
    return dir.getFileHandle(name).then(handle => handle.getFile()).then(file => file.text()).catch(() => undefined);
  }

  static parse(text: string): Playlist {
    const trimmed = text.trimStart();
    if (trimmed.startsWith("{")) return JSON.parse(trimmed);
    if (trimmed.startsWith("#RZIP")) return {};
    const lines = text.split(/\r?\n/);
    const items: Item[] = [];
    for (let at = 0; at + 6 <= lines.length && !lines[at].startsWith("default_core_path"); at += 6) {
      items.push({ path: lines[at], label: lines[at + 1] });
    }
    return { items };
  }

  setting(key: string) {
    const value = this.#config.get(key);
    return value && value !== "default" ? value : undefined;
  }

  host(path: string) {
    if (/^:[\\/]?/.test(path)) return path.replace(/^:[\\/]?/, "");
    if (!/^~[\\/]/.test(path)) return path;
    return this.#home && "../".repeat(this.#home.split("/").length) + path.slice(2);
  }

  directory(value: string | undefined) {
    const path = value?.replaceAll("\\", "/").replace(/^:\/?/, "");
    const local = this.#home && path?.startsWith(`~/${this.#home}/`) ? path.slice(this.#home.length + 3) : path;
    if (!local || /^(\/|~|[A-Za-z]:)|(^|\/)\.\.(\/|$)/.test(local)) return Promise.resolve(undefined);
    return local.split("/").filter(part => part && part !== ".").reduce<Promise<FileSystemDirectoryHandle | undefined>>(
      async (dir, part) => (await dir)?.getDirectoryHandle(part).catch(() => undefined),
      Promise.resolve(this.#root),
    );
  }

  async playlists(dirs: readonly (FileSystemDirectoryHandle | undefined)[]) {
    const lists: [FileSystemDirectoryHandle, string][] = [];
    for (const dir of dirs) {
      if (!dir) continue;
      for await (const [name, handle] of dir.entries()) {
        if (handle.kind === "file" && name.endsWith(".lpl") && !MEDIA.test(name)) lists.push([dir, name]);
      }
    }
    return lists.sort(([, a], [, b]) => Number(a.startsWith("content_")) - Number(b.startsWith("content_")) || a.localeCompare(b));
  }

  add(name: string, text: string) {
    const playlist = RetroArch.parse(text);
    const folder = playlist.scan_content_dir && this.host(playlist.scan_content_dir);
    if (folder) this.#folders.add(folder);
    for (const item of playlist.items ?? []) this.item(item, name === "content_favorites.lpl");
  }

  item({ path = "", label }: Item, favorite: boolean) {
    const archive = ARCHIVE.exec(path);
    const member = archive ? archive.index + archive[0].length : path.length + 1;
    const host = path && this.host(path.slice(0, member - 1));
    if (!host) return;
    const content = archive ? path.slice(member) : path.split(/[\\/]/).pop()!;
    const entry = this.#files.get(host) ?? { log: content.replace(/\.[^.\\/]*$/, ""), metadata: {} };
    if (label && !entry.metadata["meta.title"]) entry.metadata["meta.title"] = label;
    if (favorite) entry.metadata["user.favorite"] = true;
    this.#files.set(host, entry);
  }

  static async tally(plays: Map<string, Play>, name: string, handle: FileSystemHandle) {
    if (handle.kind !== "file" || !name.endsWith(".lrtl")) return;
    const log = await (handle as FileSystemFileHandle).getFile().then(file => file.text()).then(JSON.parse).catch(() => ({}));
    const runtime = /^(\d+):(\d+):(\d+)$/.exec(log.runtime ?? "");
    const last = /^(\d+)-(\d+)-(\d+) (\d+):(\d+):(\d+)$/.exec(log.last_played ?? "");
    const key = name.slice(0, -".lrtl".length);
    const sum = plays.get(key) ?? ZERO;
    plays.set(key, {
      time: sum.time + (runtime ? +runtime[1] * 3600 + +runtime[2] * 60 + +runtime[3] : 0),
      last: Math.max(sum.last, last && +last[1] ? new Date(+last[1], +last[2] - 1, +last[3], +last[4], +last[5], +last[6]).getTime() : 0),
      count: sum.count + (Number(log.play_count) || 0),
    });
  }

  async plays(logs: FileSystemDirectoryHandle | undefined) {
    const aggregate = new Map<string, Play>();
    const cores = new Map<string, Play>();
    for await (const [name, handle] of logs?.entries() ?? []) {
      if (handle.kind !== "directory") await RetroArch.tally(aggregate, name, handle);
      else for await (const [log, file] of (handle as FileSystemDirectoryHandle).entries()) await RetroArch.tally(cores, log, file);
    }
    for (const [key, core] of cores) {
      const total = aggregate.get(key) ?? ZERO;
      aggregate.set(key, { time: Math.max(total.time, core.time), last: Math.max(total.last, core.last), count: Math.max(total.count, core.count) });
    }
    return aggregate;
  }

  async discover(): Promise<Discovery> {
    const playlists = await this.directory(this.setting("playlist_directory")) ?? await this.directory("playlists");
    const lists = await this.playlists([
      playlists,
      await playlists?.getDirectoryHandle("builtin").catch(() => undefined),
      this.#root,
      await this.directory(this.setting("content_favorites_directory")),
      await this.directory(this.setting("content_history_directory")),
    ]);
    for (const [dir, name] of lists) {
      const text = await RetroArch.text(dir, name);
      try {
        if (text) this.add(name, text);
      } catch (error) {
        console.warn(`Skipping unreadable playlist ${name}:`, error);
      }
    }
    const logs = await this.directory(this.setting("runtime_log_directory")) ?? await playlists?.getDirectoryHandle("logs").catch(() => undefined);
    const plays = await this.plays(logs);
    return {
      folders: [...this.#folders],
      files: Array.from(this.#files, ([path, { log, metadata }]) => {
        const play = plays.get(log) ?? ZERO;
        const counted = Object.entries({ "play.time": play.time, "play.last": play.last, "play.count": play.count }).filter(([, value]) => value > 0);
        return { path, metadata: { ...metadata, ...Object.fromEntries(counted) } };
      }),
    };
  }
}

export const onDiscover: OnDiscover = async root => (await RetroArch.open(root)).discover();
