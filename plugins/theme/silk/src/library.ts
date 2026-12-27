import { Pods } from "./pods";
import type { LibraryGame } from "@polymer-fe/frontend";
import type { SelectedGame } from "@polymer-fe/theme-shell/shell";
import { Icons } from "./icons";
import type { Preferences } from "./preferences";
import { Cocoon } from "./theme";

export type Tile = {
  id: string;
  title: string;
  subtitle: string;
  description?: string;
  folder?: Tile[];
  game?: LibraryGame;
  selected?: SelectedGame;
  platform?: string;
  symbol: string;
  art?: string;
  mask?: string;
  overlay?: string;
  standalone?: boolean;
  banner?: boolean;
  hero?: string;
  logo?: string;
  favorite?: boolean;
  hidden?: boolean;
  rating?: number;
  plays: number;
  seconds: number;
  last: number;
  added: number;
};

const icons = ["media.icon", "banner.icon", "media.boxart.front", "banner.banner"];
const heroes = ["media.background", "banner.background", "media.screenshot"];
const logos = ["media.logo", "banner.logo"];
const metadataKeys = [...icons, ...heroes, ...logos, "meta.description", "meta.genre", "meta.developer", "meta.publisher",
  "meta.releasedate", "user.favorite", "user.hidden", "user.rating", "play.time", "play.last", "play.count"];
const names = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

export class Library {
  private games: LibraryGame[] = [];
  private media = new Map<string, Promise<string | undefined>>();
  private index = new Map<string, Tile>();
  private launchables = new Map<string, Tile>();
  private random: string[] = [];
  roots: Tile[] = [];
  folders: Tile[] = [];
  search = "";

  constructor(private prefs: Preferences, public theme: Cocoon) {}

  async load() {
    const games: LibraryGame[] = [];
    for (;;) {
      const result = await window.Polymer.library.games.list({ sort: "added", descending: true, offset: games.length, limit: 250, metadataKeys });
      games.push(...result.games);
      if (!result.games.length || games.length >= result.total) break;
    }
    this.games = games;
    this.random = [];
    this.media.clear();
    this.organize();
  }

  organize() {
    this.index.clear();
    this.launchables.clear();
    const games = this.games.map((game, i) => this.game(game, this.games.length - i));
    const visible = games.filter(tile => !tile.hidden);
    const systems = new Map<string, Tile[]>();
    for (const tile of visible) {
      const id = tile.game!.platform;
      if (!systems.has(id)) systems.set(id, []);
      systems.get(id)!.push(tile);
    }
    const platforms = [...systems].map(([id, items]) => this.folder("platform:" + id, items[0].subtitle, items, id));
    platforms.sort((a, b) => names.compare(a.title, b.title));
    this.folders = [
      this.folder("all", "All games", visible),
      this.folder("favorites", "Favorites", visible.filter(t => t.favorite)),
      this.folder("recent", "Recently played", visible.filter(t => t.last)),
      this.folder("most_played", "Most played", visible.filter(t => t.plays || t.seconds)),
      this.folder("unplayed", "Unplayed", visible.filter(t => !t.last && !t.plays)),
      this.folder("newly_added", "Newly added", visible.slice(0, 30)),
      this.folder("random", "Random", this.shuffle(visible)),
      this.folder("hidden", "Hidden games", games.filter(t => t.hidden)),
      ...this.prefs.folders.map(({ id, name, rule, games }) => this.folder(id, name, rule
        ? visible.filter(tile => tile.game!.metadata.some(row => row.key === rule.key && row.data.kind === "scalar" && row.data.value === rule.value))
        : this.members(games))),
      ...platforms,
    ];
    const folders = this.folders.filter(tile => !this.prefs.hiddenFolders.includes(tile.id) || tile.id === "all");
    const pods = this.prefs.pods ? Pods.tiles().filter(tile => !this.prefs.hiddenFolders.includes(tile.id)) : [];
    for (const pod of pods) {
      pod.title = this.prefs.names[pod.id] ?? pod.title;
      pod.art = this.prefs.covers[pod.id] ?? pod.art;
      this.index.set(pod.id, pod);
    }
    this.roots = this.sorted("home", [...pods, ...folders.filter(tile =>
      !pods.some(pod => pod.id === (tile.id === "all" ? "pod:picnic" : tile.id === "recent" ? "pod:log" : ""))), ...this.members(this.prefs.pins)]);
    if (!games.length) this.roots.unshift({
      id: "setup", title: "Add games", subtitle: "Choose a library folder", symbol: "newly_added",
      plays: 0, seconds: 0, last: 0, added: 0,
    });
    if (this.search) this.find(this.search);
  }

  private shuffle(games: Tile[]) {
    if (this.random.length) return this.members(this.random);
    const result = games.slice();
    for (let i = result.length - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1));
      [result[i], result[j]] = [result[j], result[i]];
    }
    this.random = result.map(tile => tile.id);
    return result;
  }

  private members(ids: string[]) {
    return ids.flatMap(id => {
      const game = this.index.get(id);
      return game?.game && !game.hidden ? [game] : [];
    });
  }

  private folder(id: string, title: string, items: Tile[], platform?: string) {
    const base = "smart_folders/" + (platform ? "by_platform/" + Cocoon.platform(platform) : id) + "/";
    const picture = this.prefs.covers[id];
    const icon = picture ?? this.theme.asset(base + "icon");
    const tile: Tile = {
      id, title: this.prefs.names[id] || title, folder: items, platform,
      subtitle: (platform ? "Platform" : "Collection") + " · " + items.length + (items.length === 1 ? " game" : " games"),
      art: icon, standalone: !picture && !!(icon || platform),
      hero: this.prefs.covers[id + "/hero"] ?? this.theme.asset(base + "hero"), logo: this.theme.asset(base + "logo"),
      symbol: platform ? Icons.platform(platform) : id, plays: 0, seconds: 0, last: 0, added: 0,
    };
    for (const item of items) {
      tile.plays += item.plays;
      tile.seconds += item.seconds;
      tile.last = Math.max(tile.last, item.last);
      tile.added = Math.max(tile.added, item.added);
    }
    this.index.set(id, tile);
    return tile;
  }

  find(text: string) {
    this.search = text;
    const query = text.toLowerCase().split(/\s+/);
    const matches = this.get("all")!.folder!.filter(tile => {
      const haystack = [tile.title, tile.subtitle, tile.game!.title, ...tile.game!.metadata.flatMap(row =>
        row.key.startsWith("meta.") && row.key !== "meta.description" && row.data.kind === "scalar" ? [row.data.value] : [])].join(" ").toLowerCase();
      return query.every(word => haystack.includes(word));
    });
    return this.folder("search", "Search · " + text, matches);
  }

  get(id: string) { return this.index.get(id); }

  values(key: string) {
    const values = new Set<string>();
    for (const tile of this.get("all")?.folder ?? []) {
      for (const row of tile.game!.metadata) {
        if (row.key === key && row.data.kind === "scalar" && typeof row.data.value === "string") values.add(row.data.value);
      }
    }
    return [...values].sort(names.compare);
  }

  playing(launchable: string) {
    return this.launchables.get(launchable);
  }

  sorted(id: string, items: Tile[]) {
    const order = this.prefs.order(id);
    const rank = new Map(order.manual.map((key, i) => [key, i]));
    if (order.by === "manual") {
      for (const item of items) if (!rank.has(item.id)) rank.set(item.id, rank.size);
    }
    const by: Record<string, (a: Tile, b: Tile) => number> = {
      manual: (a, b) => rank.get(a.id)! - rank.get(b.id)!,
      recent: (a, b) => b.last - a.last,
      most: (a, b) => b.seconds - a.seconds || b.plays - a.plays,
      added: (a, b) => b.added - a.added,
      platform: (a, b) => names.compare(a.game ? a.subtitle : a.title, b.game ? b.subtitle : b.title),
    };
    return items.slice().sort((a, b) => {
      if (order.foldersLast && !!a.folder !== !!b.folder) return a.folder ? 1 : -1;
      const diff = by[order.by]?.(a, b) || (order.by === "manual" ? 0 : names.compare(a.title, b.title));
      return order.reverse ? -diff : diff;
    });
  }

  private game(game: LibraryGame, added: number): Tile {
    const path = (game.launchables.find(item => !item.parentBinaryId) ?? game.launchables[0])?.uri;
    const base = "icon_overlays/" + Cocoon.platform(game.platform) + "/";
    const id = "game:" + game.id;
    const data = Object.fromEntries(game.metadata.flatMap(row => row.data.kind === "scalar" ? [[row.key, row.data.value]] : []));
    const tile: Tile = {
      id, game, added, platform: game.platform, symbol: "play", title: this.prefs.names[id] || game.title,
      subtitle: window.Polymer.machine(game.platform)?.name ?? game.platform, description: String(data["meta.description"] ?? ""),
      selected: path ? { game, path } : undefined, favorite: !!data["user.favorite"], hidden: !!data["user.hidden"],
      rating: Number(data["user.rating"] ?? 0), last: Number(data["play.last"] ?? 0),
      plays: Number(data["play.count"] ?? 0), seconds: Number(data["play.time"] ?? 0),
      mask: this.theme.asset(base + "mask", ["png"]) ?? this.theme.asset("icon_overlays/global/mask", ["png"]),
      overlay: this.theme.asset(base + "overlay", ["png"]) ?? this.theme.asset("icon_overlays/global/overlay", ["png"]),
    };
    for (const launch of game.launchables) {
      this.launchables.set(launch.id, tile);
      this.launchables.set(launch.uri, tile);
    }
    this.index.set(id, tile);
    return tile;
  }

  async artwork(tile: Tile) {
    if (!tile.game) return tile;
    const [art, hero, logo] = await Promise.all([icons, heroes, logos].map(keys => this.url(tile.game!, keys)));
    const icon = this.prefs.covers[tile.id] ?? art?.url;
    return {
      ...tile, art: icon, standalone: !!(icon && (tile.overlay || tile.mask)),
      banner: !this.prefs.covers[tile.id] && art?.key === "banner.banner",
      hero: this.prefs.covers[tile.id + "/hero"] ?? hero?.url, logo: logo?.url,
    };
  }

  private async url(game: LibraryGame, keys: string[]) {
    for (const key of keys) {
      const row = game.metadata.find(item => item.key === key && item.data.kind === "media" && item.data.mediaType.startsWith("image/"));
      if (!row) continue;
      if (!this.media.has(row.id)) this.media.set(row.id, window.Polymer.library.metadata.url(row.id).catch(() => undefined));
      const url = await this.media.get(row.id);
      if (url) return { key, url };
    }
  }
}
