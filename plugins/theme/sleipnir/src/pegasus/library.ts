import type { LibraryGame } from "@polymer-fe/frontend";
import { QObject } from "../engine/object";
import { Cell } from "../engine/reactive";

const MEDIA: Readonly<Record<string, readonly string[]>> = {
  "media.boxart.front": ["boxFront", "poster"], "media.boxart.back": ["boxBack"], "media.boxart.full": ["boxFull"],
  "media.logo": ["logo", "marquee", "wheel"], "media.background": ["background"], "media.label.cart": ["cartridge"],
  "media.label.disc": ["cartridge"], "media.screenshot": ["screenshot"], "media.titlescreen": ["titlescreen"], "media.video": ["video"],
};
const SCALARS = ["meta.description", "meta.publisher", "meta.genre", "meta.releasedate", "meta.developer", "meta.players", "meta.rating", "user.favorite", "play.count", "play.last", "play.time"];
export const METADATA_KEYS = [...Object.keys(MEDIA), ...SCALARS];
const STRING = { type: "string" } as const;
const ASSET_NAMES = ["boxFront", "boxBack", "boxSpine", "boxFull", "cartridge", "logo", "marquee", "bezel", "panel", "cabinetLeft", "cabinetRight", "tile", "banner", "steam", "poster", "background", "music", "screenshot", "titlescreen", "video", "wheel"];

/** A Pegasus list model: `count`, `get(index)` and `toVarArray()`. */
export class ObjectModel extends QObject {
  static override readonly properties: typeof QObject.properties = { count: { type: "int" } };
  static override readonly methods: typeof QObject.methods = ["get", "toVarArray", "isEmpty", "indexOf", "contains"];
  private items = new Cell<readonly unknown[]>([]);
  declare count: number;

  constructor(items: readonly unknown[] = []) {
    super();
    this.set(items);
  }

  set(items: readonly unknown[]) {
    this.items.write(items);
    this.property("count")!.store(items.length);
  }

  get(index: number) {
    return this.items.read()[index];
  }

  toVarArray() {
    return [...this.items.read()];
  }

  isEmpty() {
    return !this.items.read().length;
  }

  indexOf(item: unknown) {
    return this.items.read().indexOf(item);
  }

  contains(item: unknown) {
    return this.items.read().includes(item);
  }
}
QObject.install(ObjectModel);

export class GameFile extends QObject {
  static override readonly properties: typeof QObject.properties = { name: { type: "string" }, path: { type: "string" }, uri: { type: "string" }, playCount: { type: "int" }, playTime: { type: "int" }, lastPlayed: { type: "var" } };
  static override readonly methods: typeof QObject.methods = ["launch"];

  constructor(private owner: Game, path: string) {
    super();
    Object.assign(this, { name: path.split(/[\\/]/).pop() ?? path, path, uri: path, lastPlayed: owner.property("lastPlayed")!.peek() });
  }

  launch() {
    this.owner.launch();
  }
}
QObject.install(GameFile);

export class Assets extends QObject {
  static override readonly properties: typeof QObject.properties = {
    ...Object.fromEntries(ASSET_NAMES.map(name => [name, STRING])),
    ...Object.fromEntries(ASSET_NAMES.map(name => [`${name}List`, { type: "list" }])),
    screenshots: { type: "list" }, videos: { type: "list" },
  };

  constructor(private load: () => void) {
    super();
  }

  override property(name: string) {
    this.load();
    return super.property(name);
  }

  fill(urls: Iterable<readonly [string, string]>) {
    const lists = new Map<string, string[]>();
    for (const [key, url] of urls) {
      if (!url) continue;
      for (const name of MEDIA[key]) {
        const list = lists.get(name) ?? [];
        list.push(url);
        lists.set(name, list);
      }
    }
    for (const name of ASSET_NAMES) {
      const list = lists.get(name) ?? [];
      super.property(name)!.store(list[0] ?? "");
      super.property(`${name}List`)!.store(list);
    }
    super.property("screenshots")!.store(super.property("screenshotList")!.peek());
    super.property("videos")!.store(super.property("videoList")!.peek());
  }
}
QObject.install(Assets);

export type Launcher = (game: Game) => void;

export class Game extends QObject {
  static override readonly properties: typeof QObject.properties = {
    title: STRING, slug: STRING, sortBy: STRING, sortTitle: STRING, summary: STRING, description: STRING, developer: STRING, publisher: STRING, genre: STRING,
    developerList: { type: "list" }, publisherList: { type: "list" }, genreList: { type: "list" }, tagList: { type: "list" },
    release: { type: "var" }, releaseYear: { type: "int" }, releaseMonth: { type: "int" }, releaseDay: { type: "int" },
    players: { type: "int", value: 1 }, rating: { type: "real" }, favorite: { type: "bool" }, playCount: { type: "int" }, playTime: { type: "int" },
    lastPlayed: { type: "var" }, assets: { type: "var" }, collections: { type: "var" }, files: { type: "var" }, extra: { type: "var" }, missing: { type: "bool" },
  };
  static override readonly methods: typeof QObject.methods = ["launch"];
  private media: Promise<void> | null = null;
  private syncing = false;

  constructor(public game: LibraryGame, private launcher: Launcher) {
    super();
    Object.assign(this, { assets: new Assets(() => this.loadMedia()), collections: new ObjectModel(), files: new ObjectModel(), extra: {} });
    this.update(game);
  }

  get path() {
    return (this.game.launchables.find(item => !item.parentBinaryId) ?? this.game.launchables[0])?.uri ?? "";
  }

  private scalar(key: string) {
    const entry = this.game.metadata.find(item => item.key === key && item.data.kind === "scalar");
    return entry && entry.data.kind === "scalar" ? String(entry.data.value) : "";
  }

  update(game: LibraryGame) {
    this.game = game;
    const release = /^(\d{4})(?:-(\d{2}))?(?:-(\d{2}))?/.exec(this.scalar("meta.releasedate"));
    const date = release ? new Date(Number(release[1]), Number(release[2] ?? 1) - 1, Number(release[3] ?? 1)) : new Date(Number.NaN);
    const last = Number(this.scalar("play.last"));
    const players = this.scalar("meta.players").match(/\d+/g)?.map(Number) ?? [1];
    const split = (text: string) => text.split(/\s*[,/]\s*/).filter(Boolean);
    this.syncing = true;
    Object.assign(this, {
      title: game.title, slug: game.title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, ""), sortBy: game.title, sortTitle: game.title, description: this.scalar("meta.description"),
      summary: this.scalar("meta.description").split(/(?<=[.!?])\s/)[0] ?? "", developer: this.scalar("meta.developer"),
      publisher: this.scalar("meta.publisher"), genre: this.scalar("meta.genre"), developerList: split(this.scalar("meta.developer")),
      publisherList: split(this.scalar("meta.publisher")), genreList: split(this.scalar("meta.genre")), release: date,
      releaseYear: release ? date.getFullYear() : 0, releaseMonth: release ? date.getMonth() + 1 : 0, releaseDay: release ? date.getDate() : 0,
      players: Math.max(...players), rating: Number.parseFloat(this.scalar("meta.rating")) || 0, favorite: this.scalar("user.favorite") === "true",
      playCount: Number(this.scalar("play.count")) || 0, playTime: Math.round(Number(this.scalar("play.time")) || 0),
      lastPlayed: last ? new Date(last) : new Date(Number.NaN),
    });
    (this.property("files")!.peek() as ObjectModel).set([new GameFile(this, this.path)]);
    this.syncing = false;
    if (this.media) {
      this.media = null;
      this.loadMedia();
    }
  }

  private loadMedia() {
    if (this.media) return;
    const media = this.game.metadata.filter(item => item.data.kind === "media" && Object.hasOwn(MEDIA, item.key));
    const pending = Promise.all(media.map(async entry => [entry.key, await window.Polymer.library.metadata.url(entry.id)] as const)).then(entries => {
      if (this.media === pending) (this.property("assets")!.peek() as Assets).fill(entries);
    });
    this.media = pending;
  }

  override changed(name: string) {
    super.changed(name);
    if (name === "favorite" && !this.syncing) {
      void window.Polymer.library.metadata.set(this.game.id, "user.favorite", this.property("favorite")!.peek() ? true : null);
    }
  }

  launch() {
    this.launcher(this);
  }
}
QObject.install(Game);

export class Collection extends QObject {
  static override readonly properties: typeof QObject.properties = {
    name: STRING, shortName: STRING, summary: STRING, description: STRING, sortBy: STRING,
    games: { type: "var" }, assets: { type: "var" }, extra: { type: "var" }, files: { type: "var" },
  };

  constructor(name: string, shortName: string, games: Game[]) {
    super();
    const models = new ObjectModel(games);
    Object.assign(this, { name, shortName, sortBy: name, games: models, assets: new Assets(() => {}), extra: {}, files: new ObjectModel() });
    for (const game of games) (game.property("collections")!.peek() as ObjectModel).set([this]);
  }
}
QObject.install(Collection);
