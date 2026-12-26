import type { PackageConfiguration } from "./polymer";
import type { LibraryEntry } from "./library-state";

export class RecentGames {
  private loaded = false;

  constructor(private readonly key: string, private readonly limit: number) {}

  async load(): Promise<LibraryEntry[] | undefined> {
    try {
      const stored = JSON.parse(await localStorage.getItem(this.key) || "[]");
      return Array.isArray(stored) ? stored : undefined;
    } catch {
      return undefined;
    } finally {
      this.loaded = true;
    }
  }

  save(entries: readonly LibraryEntry[]) {
    const serialized = JSON.stringify(entries);
    if (this.loaded) void Promise.resolve(localStorage.setItem(this.key, serialized)).catch(() => {});
  }

  /** Puts `draft` first, under the library's `name` for it, since a draft names only its file. */
  add(entries: readonly LibraryEntry[], draft: PackageConfiguration, name = draft.name): LibraryEntry[] {
    const entry: LibraryEntry = { path: draft.path, name, platform: draft.platform, emulator: draft.selectedEmulator, playedAt: Date.now() };
    return [entry, ...entries.filter(item => item.path !== entry.path)].slice(0, this.limit);
  }
}
