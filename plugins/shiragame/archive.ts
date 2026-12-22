import { caches } from "polymer:plugin";
import { download } from "polymer:download";
import { unarchive } from "polymer:unarchive";

const LATEST_URL = "https://api.github.com/repos/SnowflakePowered/shiragame/releases/latest";
const RELEASE_URL = "https://github.com/SnowflakePowered/shiragame/releases/download";
const MAX_ARCHIVE_BYTES = 256 * 1024 * 1024;
const MAX_DATABASE_BYTES = 1024 * 1024 * 1024;

export class ShiragameArchive {
  constructor(readonly tag: string) {}

  static async latest(): Promise<ShiragameArchive> {
    const response = await fetch(LATEST_URL);
    if (!response.ok) throw new Error(`Shiragame release request failed with ${response.status}`);
    const { tag_name } = await response.json();
    if (typeof tag_name !== "string" || !tag_name) throw new Error("Shiragame release has no tag");
    return new ShiragameArchive(tag_name);
  }

  async download(path: string): Promise<void> {
    const url = `${RELEASE_URL}/${encodeURIComponent(this.tag)}/shiragame.db.zip`;
    await download(url, caches.download.open(path), { maxByteLength: MAX_ARCHIVE_BYTES });
  }

  /** Extracts the archive into a directory and returns the path of its `shiragame.db`. */
  async extract(archive: string, directory: string): Promise<string> {
    await unarchive(caches.download.open(archive, { read: false }), caches.download.directory(directory));
    const path = `${directory}/shiragame.db`;
    let size: number;
    try { size = caches.download.open(path, { read: false }).size; }
    catch { throw new Error("Shiragame archive must contain shiragame.db"); }
    if (size <= 0 || size > MAX_DATABASE_BYTES) throw new Error("Shiragame database exceeds the extraction limit");
    return path;
  }
}
