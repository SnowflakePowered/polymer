import type { GameData, SystemData } from "../data/library";
import type { Component } from "../render/component";

export type EsdeData = {
  system: SystemData;
  game: GameData | null;
  count: number;
  selector?: (name: string, entry: number) => GameData | null;
};

export interface Updatable {
  update(data: EsdeData): void;
}

const mediaKeys: Readonly<Record<string, readonly string[]>> = {
  cover: ["media.boxart.front"], backcover: ["media.boxart.back"], "3dbox": ["media.boxart.full"],
  physicalmedia: ["media.label.disc", "media.label.cart"], marquee: ["media.logo"], fanart: ["media.background"],
  screenshot: ["media.screenshot"], titlescreen: ["media.titlescreen"], miximage: [], video: ["media.video"],
};

/** Resolves ES-DE `imageType`, `metadata` and `systemdata` values from Polymer's library. */
export class EsdeMedia {
  static types(list: string) {
    return list.split(/[\s,]+/).filter(Boolean).flatMap(type => type === "image" ? ["miximage", "screenshot", "titlescreen", "cover"] : [type]);
  }

  static keys(list: string) {
    return EsdeMedia.types(list).flatMap(type => mediaKeys[type] ?? []);
  }

  static url(game: GameData | null, list: string) {
    if (!game) return "";
    for (const key of EsdeMedia.keys(list)) {
      const url = game.url(key);
      if (url) return url;
    }
    return "";
  }

  static game(data: EsdeData, component: Component) {
    if (!data.selector) return data.game;
    return data.selector(component.string("gameselector"), component.number("gameselectorEntry", 0));
  }

  static metadata(game: GameData | null, data: EsdeData, name: string): string {
    const system = data.system;
    const field = (key: string) => String(game?.get(key) ?? "");
    const values: Record<string, () => string> = {
      name: () => game?.game.title ?? "", description: () => field("desc"), developer: () => field("developer"),
      publisher: () => field("publisher"), genre: () => field("genre"), players: () => field("players"),
      rating: () => game ? String(Math.round(Number(game.get("rating") ?? 0) * 10) / 2) : "",
      playcount: () => game ? String(game.number("play.count")) : "",
      favorite: () => game ? String(game.favorite) : "",
      playtime: () => String(game?.get("gametime") ?? ""), systemName: () => system.esdeFolder, systemFullname: () => system.fullName,
      sourceSystemName: () => system.esdeFolder, sourceSystemFullname: () => system.fullName,
      physicalName: () => game?.path.split(/[\\/]/).pop()?.replace(/\.[^.]*$/, "") ?? "",
    };
    return values[name]?.() ?? "";
  }

  static systemdata(data: EsdeData, name: string): string {
    const { count, system } = data;
    const plural = (word: string) => `${count} ${word}${count === 1 ? "" : "s"}`;
    const values: Record<string, string> = {
      name: system.esdeFolder, fullname: system.fullName, gamecount: `${plural("game")} available`,
      gamecountGames: plural("game"), gamecountGamesNoText: String(count), gamecountFavorites: `${system.favorites} favorite${system.favorites === 1 ? "" : "s"}`,
      gamecountFavoritesNoText: String(system.favorites),
    };
    return values[name] ?? "";
  }
}
