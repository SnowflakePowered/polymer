const PREFIX = "picture:";

/** Pictures chosen as page backgrounds, copied into the theme's own storage. */
export class PagePicture {
  static is(wallpaper: string | undefined): wallpaper is string { return !!wallpaper?.startsWith(PREFIX); }

  static url(wallpaper: string) { return `theme-data:///${wallpaper.slice(PREFIX.length)}`; }

  /** Asks for a picture and keeps a copy of it, dropping the copies no page in `used` shows. Null when dismissed. */
  static async choose(used: readonly string[]): Promise<string | null> {
    const picked = await showOpenFilePicker({ types: [{ description: "Pictures", accept: { "image/*": [".png", ".jpg", ".jpeg", ".webp"] } }] })
      .catch(error => { if (error?.name === "AbortError") return []; throw error; });
    if (!picked.length) return null;
    const file = await picked[0].getFile(), storage = await navigator.storage.getDirectory();
    const name = `page-${Math.random().toString(36).slice(2, 10)}.${file.name.split(".").pop()!.toLowerCase()}`;
    const writable = await (await storage.getFileHandle(name, { create: true })).createWritable();
    await writable.write(await file.arrayBuffer());
    await writable.close();
    const kept = [name, ...used.filter(PagePicture.is).map(wallpaper => wallpaper.slice(PREFIX.length))];
    const stale: string[] = [];
    for await (const [entry] of storage.entries()) if (entry.startsWith("page-") && !kept.includes(entry)) stale.push(entry);
    for (const entry of stale) await storage.removeEntry(entry);
    return `${PREFIX}${name}`;
  }
}
