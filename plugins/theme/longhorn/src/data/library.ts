import type { LibraryGame, MachineSpec } from "@polymer-fe/frontend";
import type { Bindable, Bound } from "../render/binding";
import { Capabilities, EsdeTheme, type Selection } from "../esde/theme";
import { Theme, type ThemeContext } from "../theme/theme";
import { themeFolders } from "@polymer-fe/theme-shell/systems";
import { esdeFolders } from "./systems";

const mediaKeys = ["media.boxart.front", "media.boxart.back", "media.boxart.full", "media.logo", "media.background", "media.label.disc", "media.label.cart", "media.screenshot", "media.titlescreen", "media.video"];
const artwork: Readonly<Record<string, string>> = {
  image: "media.boxart.front", thumbnail: "media.boxart.front", boxart: "media.boxart.front", boxback: "media.boxart.back",
  marquee: "media.logo", wheel: "media.logo", video: "media.video", fanart: "media.background", titleshot: "media.titlescreen",
  screenshot: "media.screenshot", cartridge: "media.label.cart", disc: "media.label.disc", boxartfull: "media.boxart.full",
};
const sharedKeys = ["user.favorite", "user.hidden", "play.count", "play.last", "play.time", "play.suspended", "play.suspended.version"];
const metadataKeys = [...mediaKeys, ...sharedKeys, "meta.description", "meta.publisher", "meta.genre", "meta.releasedate", "meta.developer", "meta.players", "meta.rating"];

export type Settings = Omit<ThemeContext, "system" | "variables"> & { esde: Selection };

export class GameData implements Bindable {
  readonly kind = "game";
  private media = new Map<string, string>();
  private loading: Promise<void> | null = null;

  constructor(public game: LibraryGame, readonly system: SystemData) {}

  get path() {
    return (this.game.launchables.find(item => !item.parentBinaryId) ?? this.game.launchables[0])?.uri ?? "";
  }

  private scalar(key: string) {
    const entry = this.game.metadata.find(item => item.key === key && item.data.kind === "scalar");
    return entry && entry.data.kind === "scalar" ? String(entry.data.value) : "";
  }

  private static date(text: string) {
    const match = /^(\d{4})(?:-(\d{2}))?(?:-(\d{2}))?/.exec(text);
    return match ? `${match[1]}${match[2] ?? "01"}${match[3] ?? "01"}T000000` : "";
  }

  static stamp(milliseconds: number) {
    if (!milliseconds) return "";
    const date = new Date(milliseconds), pad = (value: number) => String(value).padStart(2, "0");
    return `${date.getFullYear()}${pad(date.getMonth() + 1)}${pad(date.getDate())}T${pad(date.getHours())}${pad(date.getMinutes())}${pad(date.getSeconds())}`;
  }

  number(key: string) {
    return Number(this.scalar(key)) || 0;
  }

  get hidden() {
    return this.scalar("user.hidden") === "true";
  }

  get favorite() {
    return this.scalar("user.favorite") === "true";
  }

  get suspended() {
    return this.has("play.suspended");
  }

  toggleFavorite() {
    return window.Polymer.library.metadata.set(this.game.id, "user.favorite", this.favorite ? null : true);
  }

  async refresh() {
    const game = await window.Polymer.library.games.get(this.game.id);
    if (!game) return;
    this.game = game;
    if (this.loading) {
      await this.loading;
      this.media.clear();
      this.loading = null;
      await this.load();
    }
  }

  static duration(seconds: number) {
    if (!seconds) return "";
    const hours = Math.floor(seconds / 3600), minutes = Math.floor(seconds % 3600 / 60);
    return hours ? `${hours}h ${String(minutes).padStart(2, "0")}m` : minutes ? `${minutes}m` : `${Math.round(seconds)}s`;
  }

  load() {
    this.loading ??= Promise.all(mediaKeys.map(async key => {
      const entry = this.game.metadata.find(item => item.key === key && item.data.kind === "media");
      if (entry) this.media.set(key, await window.Polymer.library.metadata.url(entry.id));
    })).then(() => undefined);
    return this.loading;
  }

  has(key: string) {
    return this.game.metadata.some(item => item.key === key);
  }

  url(key: string) {
    return this.media.get(key) ?? "";
  }

  get(name: string): Bound {
    if (Object.hasOwn(artwork, name)) return this.url(artwork[name]);
    const rating = Number.parseFloat(this.scalar("meta.rating"));
    const values: Record<string, Bound> = {
      name: this.game.title,
      desc: this.scalar("meta.description"), genre: this.scalar("meta.genre"), publisher: this.scalar("meta.publisher"),
      developer: this.scalar("meta.developer"), players: this.scalar("meta.players"),
      releasedate: GameData.date(this.scalar("meta.releasedate")), rating: Number.isNaN(rating) ? 0 : rating,
      stars: Number.isNaN(rating) ? "" : "★".repeat(Math.round(rating * 5)),
      favorite: this.favorite, hidden: this.hidden, kidgame: false,
      playcount: String(this.number("play.count")), lastplayed: GameData.stamp(this.number("play.last")),
      gametime: GameData.duration(this.number("play.time")), folder: false, virtualfolder: false, placeholder: false,
      manual: "", hasManual: false, tags: "", cheevos: false, savestate: this.suspended,
      gunGame: false, wheelGame: false, directory: "", path: this.path, system: this.system,
    };
    return name in values ? values[name] : null;
  }
}

export class SystemData implements Bindable {
  readonly kind = "system";
  readonly folder: string;
  readonly esdeFolder: string;
  private cached: Theme | null = null;
  private esdeThemes = new Map<string, EsdeTheme>();
  private loaded: Promise<GameData[]> | null = null;
  private stats = { played: 0, gamesPlayed: 0, gameTime: "", lastPlayedDateTime: "", hidden: 0, mostPlayed: "", lastPlayedDate: "" };
  favorites = 0;
  filter = "";

  constructor(readonly platform: string, readonly spec: MachineSpec | null, readonly count: number, private settings: Settings) {
    this.folder = themeFolders[platform] ?? platform.toLowerCase();
    this.esdeFolder = esdeFolders[platform] ?? this.folder;
  }

  get fullName() {
    return this.spec?.name ?? this.platform;
  }

  get releaseYear() {
    const years = (this.spec?.regions ?? []).map(region => region.releaseDate?.slice(0, 4)).filter((year): year is string => !!year).sort();
    return years[0] ?? "";
  }

  private variables(screen: { width: number; height: number }): Record<string, string> {
    const ratio = Theme.ratio(screen.width, screen.height);
    return {
      "global.help": "true", "global.clock": "true", "global.architecture": this.settings.arch, "global.cheevos": "false",
      "global.netplay": "false", "screen.width": String(screen.width), "screen.height": String(screen.height),
      "screen.ratio": ratio, "screen.vertical": String(screen.height > screen.width), "system.cheevos": "false",
      "system.netplay": "false", "system.savestates": "true", "system.sortedBy": this.spec?.manufacturer ?? "",
      "system.showSystemName": "false", "system.releaseYearOrNull": this.releaseYear, "system.releaseYear": this.releaseYear || "Unknown",
      "system.name": this.folder, "system.fullName": this.fullName, "system.manufacturer": this.spec?.manufacturer ?? "",
      "system.theme": this.folder, "system.hardwareType": this.spec?.kind ?? "", "system.group": "", "system.command": "",
      "system.collection": "false",
    };
  }

  theme() {
    this.cached ??= new Theme({ ...this.settings, system: this.folder, variables: this.variables(this.settings.screen) });
    return this.cached;
  }

  reset() {
    this.cached = null;
    this.esdeThemes.clear();
  }

  esde(trigger = "") {
    let theme = this.esdeThemes.get(trigger);
    if (theme) return theme;
    const { root, screen, esde } = this.settings;
    const variables: Record<string, string> = {};
    for (const [key, value] of [["name", this.esdeFolder], ["fullName", this.fullName], ["theme", this.esdeFolder]]) {
      Object.assign(variables, { [`system.${key}`]: value, [`system.${key}.noCollections`]: value, [`system.${key}.autoCollections`]: "\b", [`system.${key}.customCollections`]: "\b" });
    }
    theme = new EsdeTheme(Capabilities.of(root), { root, system: this.esdeFolder, variables, selection: esde, screen, locale: "en_US", trigger: trigger || undefined });
    this.esdeThemes.set(trigger, theme);
    return theme;
  }

  logo() {
    return this.theme().view("system")?.element("logo")?.string("path") ?? "";
  }

  games() {
    this.loaded ??= this.readGames();
    return this.loaded;
  }

  private async readGames() {
    const games: GameData[] = [];
    while (games.length < this.count) {
      const page = await window.Polymer.library.games.list({ platforms: [this.platform], sort: "title", offset: games.length, limit: 5000, metadataKeys });
      games.push(...page.games.map(game => new GameData(game, this)));
      if (!page.games.length || games.length >= page.total) break;
    }
    this.updateStats(games);
    return games.sort((a, b) => Number(b.favorite) - Number(a.favorite));
  }

  private updateStats(games: GameData[]) {
    let played = 0, gamesPlayed = 0, seconds = 0, hidden = 0, last = 0, longest = 0, launches = 0, mostPlayed = "", frequent = "";
    for (const game of games) {
      if (game.hidden) hidden++;
      const count = game.number("play.count"), time = game.number("play.time");
      if (count > 0) gamesPlayed++;
      played += count;
      seconds += time;
      last = Math.max(last, game.number("play.last"));
      if (time > longest) { longest = time; mostPlayed = game.game.title; }
      if (count > launches) { launches = count; frequent = game.game.title; }
    }
    const date = new Date(last);
    const parts = [Math.floor(seconds / 86400), Math.floor(seconds / 3600) % 24, Math.floor(seconds / 60) % 60, Math.floor(seconds % 60)];
    const gameTime = seconds ? parts.slice(seconds >= 86400 ? 0 : seconds >= 3600 ? 1 : 2).map(n => String(n).padStart(2, "0")).join(":") : "";
    this.stats = {
      played, gamesPlayed, gameTime, hidden, mostPlayed: mostPlayed || frequent,
      lastPlayedDate: last ? date.toLocaleDateString() : "", lastPlayedDateTime: last ? date.toLocaleString() : "",
    };
  }

  async randomMedia(type: string, previous = "") {
    const key = artwork[type];
    const candidates = (await this.games()).filter(game => game.has(key) && !game.hidden && (!previous || game.url(key) !== previous));
    const game = candidates[Math.floor(Math.random() * candidates.length)];
    if (!game) return previous;
    await game.load();
    return game.url(key);
  }

  /** The games whose title contains the search filter. */
  async filtered() {
    const games = await this.games(), filter = this.filter.toLocaleLowerCase();
    return filter ? games.filter(game => game.game.title.toLocaleLowerCase().includes(filter)) : games;
  }

  async countFavorites() {
    const { total } = await window.Polymer.library.games.list({ platforms: [this.platform], limit: 1, metadataKeys: [], where: { "user.favorite": true } });
    this.favorites = total;
  }

  /** Refreshes a changed game of this system, if it is one, returning it. */
  async changed(rootBinaryId: string, keys: readonly string[]) {
    const game = this.loaded && (await this.loaded).find(item => item.game.id === rootBinaryId);
    if (keys.includes("user.favorite") && (game || !this.loaded)) await this.countFavorites();
    if (game) {
      await game.refresh();
      this.updateStats(await this.games());
    }
    return game || null;
  }

  get(name: string): Bound {
    const values: Record<string, Bound> = {
      name: this.folder, fullName: this.fullName, theme: this.folder, manufacturer: this.spec?.manufacturer ?? "",
      releaseYear: this.releaseYear, hardwareType: this.spec?.kind ?? "", collection: false, logo: this.logo(),
      showManual: false, showSaveStates: false, showCheevos: false, showFlags: false, showFavorites: true, showGun: false,
      showWheel: false, hasfilter: !!this.filter, filter: this.filter, total: this.count, gameCount: this.count, favorites: this.favorites, ...this.stats,
    };
    return name in values ? values[name] : null;
  }
}

export class Library {
  static async systems(settings: Settings) {
    const platforms = await window.Polymer.library.games.platforms();
    const systems = await Promise.all(platforms.map(async platform => {
      const { total } = await window.Polymer.library.games.list({ platforms: [platform], limit: 1, metadataKeys: [] });
      const system = new SystemData(platform, window.Polymer.machine(platform), total, settings);
      await system.countFavorites();
      return system;
    }));
    return systems.filter(system => system.count > 0).sort((a, b) => a.fullName.localeCompare(b.fullName));
  }
}
