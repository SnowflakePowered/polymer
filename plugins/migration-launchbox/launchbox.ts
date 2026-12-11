import { parseXmlStreamFromBytes } from "jsr:@std/xml/parse-stream";
import type { MigratedMetadata, OnDiscover } from "polymer:api";

type Fields = Record<string, string>;
type Entry = { path: string, metadata?: MigratedMetadata };

const PLATFORM_TAGS = new Set(["Game", "AdditionalApplication"]);
const PLAYLIST_TAGS = new Set(["Playlist", "PlaylistGame"]);
const NOT_A_ROM = /^[a-z][a-z0-9+.-]+:|\.(exe|bat|cmd|com|lnk|url|ps1)$/i;

class LaunchBoxLibrary {
  readonly categories = new Map<string, Record<string, string>>();
  readonly files = new Map<string, Entry>();

  constructor(readonly root: FileSystemDirectoryHandle) {}

  static async read(handle: FileSystemFileHandle, tags: ReadonlySet<string>, onRecord: (tag: string, fields: Fields) => void): Promise<void> {
    let tag = "";
    let fields: Fields = {};
    let field = "";
    let text = "";
    await parseXmlStreamFromBytes((await handle.getFile()).stream(), {
      onStartElement(name: string) {
        if (tags.has(name)) { tag = name; fields = {}; }
        else if (tag) { field = name; text = ""; }
      },
      onText(value: string) { if (field) text += value; },
      onEndElement(name: string) {
        if (field === name) { fields[name] = text.trim(); field = ""; }
        else if (tag === name) { onRecord(tag, fields); tag = ""; }
      },
    });
  }

  static metadata(game: Fields): Record<string, string | number | boolean> {
    const values: [string, string | number | boolean | undefined][] = [
      ["meta.title", game.Title],
      ["meta.description", game.Notes],
      ["meta.publisher", game.Publisher || game.Developer],
      ["meta.genre", game.Genre?.split(";")[0].trim()],
      ["meta.releasedate", game.ReleaseDate?.match(/^\d{4}-\d{2}-\d{2}/)?.[0]],
      ["user.favorite", game.Favorite === "true"],
      ["user.hidden", game.Hide === "true"],
      ["user.rating", Math.min(Math.max(Number(game.StarRatingFloat ?? 0), Number(game.StarRating ?? 0)) / 5, 1)],
      ["play.count", Number(game.PlayCount)],
      ["play.time", Number(game.PlayTime)],
      ["play.last", game.LastPlayedDate?.startsWith("1970-") ? undefined : Date.parse(game.LastPlayedDate)],
    ];
    return Object.fromEntries(values.filter((entry): entry is [string, string | number | boolean] => entry[1] === true || (typeof entry[1] === "string" && entry[1].length > 0) || (typeof entry[1] === "number" && Number.isFinite(entry[1]) && entry[1] > 0)));
  }

  async xmlFiles(name: string): Promise<FileSystemFileHandle[]> {
    const directory = await (await this.root.getDirectoryHandle("Data")).getDirectoryHandle(name);
    const files: FileSystemFileHandle[] = [];
    for await (const handle of directory.values()) {
      if (handle.kind === "file" && /\.xml$/i.test(handle.name)) files.push(handle as FileSystemFileHandle);
    }
    return files.sort((a, b) => a.name.localeCompare(b.name));
  }

  async readPlaylist(handle: FileSystemFileHandle): Promise<void> {
    let name = "";
    const ids: string[] = [];
    await LaunchBoxLibrary.read(handle, PLAYLIST_TAGS, (tag, fields) => {
      if (tag === "Playlist") name = fields.Name ?? "";
      else if (fields.GameId) ids.push(fields.GameId);
    });
    const slug = name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "");
    if (!slug) return;
    for (const id of ids) this.categories.set(id, { ...this.categories.get(id), [`user.category.${slug}`]: name });
  }

  async readPlatform(handle: FileSystemFileHandle): Promise<void> {
    await LaunchBoxLibrary.read(handle, PLATFORM_TAGS, (tag, fields) => {
      const path = fields.ApplicationPath ?? "";
      if (!path || NOT_A_ROM.test(path)) return;
      if (tag === "Game") this.files.set(path, { path, metadata: { ...LaunchBoxLibrary.metadata(fields), ...this.categories.get(fields.ID) } });
      else if (!this.files.has(path)) this.files.set(path, { path });
    });
  }

  async discover() {
    const playlists = await this.xmlFiles("Playlists").catch((error) => error instanceof DOMException && error.name === "NotFoundError" ? [] : Promise.reject(error));
    for (const playlist of playlists) await this.readPlaylist(playlist);
    for (const platform of await this.xmlFiles("Platforms")) await this.readPlatform(platform);
    return { folders: [], files: [...this.files.values()] };
  }
}

export const onDiscover: OnDiscover = (root) => new LaunchBoxLibrary(root).discover();

export default { onDiscover };
