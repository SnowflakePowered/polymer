import type { LibraryGame, LibraryGameQuery } from "@polymer-fe/frontend";
import type { SelectedGame } from "@polymer-fe/theme-shell/shell";
import { Cocoon } from "./theme";

export type Tile = {
  title: string;
  subtitle: string;
  description?: string;
  folder?: LibraryGameQuery;
  selected?: SelectedGame;
  art?: string;
  mask?: string;
  overlay?: string;
  hero?: string;
  logo?: string;
};

const icons = ["media.icon", "banner.icon", "media.boxart.front", "banner.banner"];
const heroes = ["media.background", "banner.background", "media.screenshot"];
const logos = ["media.logo", "banner.logo"];

export class Library {
  constructor(private theme: Cocoon) {}

  async folders() {
    const platforms = await window.Polymer.library.games.platforms();
    const systems = platforms.map(id => this.folder(window.Polymer.machine(id)?.name ?? id,
      "by_platform/" + Cocoon.platform(id), { platforms: [id] }));
    systems.sort((a, b) => a.title.localeCompare(b.title));
    return [...this.collections(), ...systems];
  }

  collections() {
    return [this.folder("All games", "all", {}), this.folder("Favorites", "favorites", { where: { "user.favorite": true } })];
  }

  private folder(title: string, key: string, folder: LibraryGameQuery): Tile {
    const base = "smart_folders/" + key + "/";
    return {
      title, folder, subtitle: folder.platforms ? "Platform" : "Collection",
      art: this.theme.asset(base + "icon"), hero: this.theme.asset(base + "hero"), logo: this.theme.asset(base + "logo"),
    };
  }

  async games(query: LibraryGameQuery, offset: number, limit: number) {
    const result = await window.Polymer.library.games.list({
      ...query, sort: "title", offset, limit, metadataKeys: [...icons, ...heroes, ...logos, "meta.description"],
    });
    return { total: result.total, tiles: await Promise.all(result.games.map(game => this.game(game))) };
  }

  private async game(game: LibraryGame): Promise<Tile> {
    const path = (game.launchables.find(item => !item.parentBinaryId) ?? game.launchables[0])?.uri;
    const base = "icon_overlays/" + Cocoon.platform(game.platform) + "/";
    const [art, hero, logo] = await Promise.all([icons, heroes, logos].map(keys => this.media(game, keys)));
    const description = game.metadata.find(row => row.key === "meta.description")?.data;
    return {
      title: game.title, subtitle: window.Polymer.machine(game.platform)?.name ?? game.platform,
      description: description?.kind === "scalar" ? String(description.value) : undefined,
      selected: path ? { game, path } : undefined, art, hero, logo,
      mask: art && this.theme.asset(base + "mask", ["png"]), overlay: art && this.theme.asset(base + "overlay", ["png"]),
    };
  }

  private async media(game: LibraryGame, keys: string[]) {
    for (const key of keys) {
      const row = game.metadata.find(item => item.key === key && item.data.kind === "media" && item.data.mediaType.startsWith("image/"));
      if (!row) continue;
      try {
        return await window.Polymer.library.metadata.url(row.id);
      } catch (error) {
        console.warn("silk: unavailable artwork", error);
      }
    }
  }
}
