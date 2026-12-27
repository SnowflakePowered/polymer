import type { GameData, SystemData } from "../data/library";
import { Component, type Screen } from "../render/component";
import type { HelpPrompt } from "../render/help";
import { ThemeElement, ThemeView } from "../theme/model";
import { EsdeMedia, type EsdeData, type Updatable } from "./data";
import { EsdeBadges, EsdeClock, EsdeDateTime, EsdeGamelistInfo, EsdeHelp, EsdeImage, EsdeRating, EsdeText, EsdeVideo } from "./render/elements";
import { EsdeCarousel, EsdeGrid, EsdePrimary, EsdeTextList } from "./render/lists";
import { EsdeSystemStatus } from "./render/status";
import type { EsdeTheme } from "./theme";

type ComponentClass = new (screen: Screen, type: string, name: string) => Component;

const classes: Readonly<Record<string, readonly [ComponentClass, number]>> = {
  image: [EsdeImage, 30], video: [EsdeVideo, 30], animation: [EsdeImage, 35], badges: [EsdeBadges, 35],
  text: [EsdeText, 40], datetime: [EsdeDateTime, 40], gamelistinfo: [EsdeGamelistInfo, 45], rating: [EsdeRating, 45],
  carousel: [EsdeCarousel, 50], grid: [EsdeGrid, 50], textlist: [EsdeTextList, 50], helpsystem: [EsdeHelp, 1e6], clock: [EsdeClock, 1e6],
  systemstatus: [EsdeSystemStatus, 1e6],
};

const primaries = new Set(["carousel", "grid", "textlist"]);

/** A screen of an ES-DE theme: its elements in ES-DE's stacking order, with one navigable primary element. */
export abstract class EsdeView {
  readonly root: Component;
  protected components: Component[] = [];
  protected primary: EsdePrimary | null = null;
  private help: EsdeHelp | null = null;
  private sounds = new Map<string, string>();

  constructor(protected screen: Screen, host: HTMLElement) {
    this.root = new Component(screen, "view", "view");
    this.root.set("size", [1, 1]);
    host.appendChild(this.root.node);
  }

  private create(type: string, name: string, element: ThemeElement) {
    const [Class, zIndex] = classes[type];
    const component = new Class(this.screen, type, name);
    component.defaultZIndex = zIndex;
    component.applyTheme(element);
    return component;
  }

  private static included(element: ThemeElement) {
    if (!classes[element.type] || !element.bool("visible", true)) return false;
    if (["none", "menu"].includes(element.string("scope"))) return false;
    return element.type !== "animation" || /\.gif$/i.test(element.string("path"));
  }

  protected build(view: ThemeView | undefined, sounds: ThemeView | undefined, keepPrimary: boolean) {
    const kept = keepPrimary ? this.primary : null;
    for (const component of this.root.children) {
      if (component === kept) continue;
      component.stop(false);
      component.node.remove();
    }
    this.root.children.length = 0;
    this.components = [];
    this.primary = kept;
    if (kept) this.root.add(kept);
    this.help = null;
    for (const source of [sounds, view]) source?.elements.forEach((element, key) => { if (element.type === "sound") this.sounds.set(key.slice(6), element.string("path")); });
    const elements = [...view?.elements ?? []].sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0);
    for (const [key, element] of elements) {
      if (!EsdeView.included(element)) continue;
      const primary = primaries.has(element.type);
      if (primary && (this.primary || kept)) continue;
      const component = this.create(element.type, key, element);
      if (primary) this.primary = component as EsdePrimary;
      if (component instanceof EsdeHelp) this.help ??= component;
      this.components.push(component);
      this.root.add(component);
    }
    if (!this.primary) {
      this.primary = this.create(this.defaultPrimary, "primary", new ThemeElement()) as EsdePrimary;
      this.root.add(this.primary);
    }
    if (!elements.some(([, element]) => element.type === "helpsystem")) {
      this.help = this.create("helpsystem", "help", new ThemeElement()) as EsdeHelp;
      this.components.push(this.help);
      this.root.add(this.help);
    }
    this.help?.prompt(this.prompts());
    if (!elements.some(([, element]) => element.type === "systemstatus")) {
      const status = this.create("systemstatus", "systemstatus", new ThemeElement());
      this.components.push(status);
      this.root.add(status);
    }
  }

  protected get defaultPrimary() {
    return "textlist";
  }

  protected update(data: EsdeData) {
    for (const component of this.components) (component as Partial<Updatable>).update?.(data);
  }

  protected play(sound: string) {
    const path = this.sounds.get(sound);
    if (path) this.screen.play(path);
  }

  protected abstract prompts(): readonly HelpPrompt[];

  refreshed(_game: GameData | null) {}

  abstract handle(action: string, direction?: string): boolean;

  get cursor() {
    return this.primary?.cursor ?? 0;
  }

  suspend(active: boolean) {
    for (const component of this.components) if (component instanceof EsdeVideo) component.suspend(active);
  }

  dispose() {
    this.root.children.forEach(component => component.stop(false));
    this.root.node.remove();
  }
}

export class EsdeSystemView extends EsdeView {
  private picks = new Map<string, GameData[]>();
  private revision = 0;

  constructor(screen: Screen, host: HTMLElement, private systems: SystemData[], cursor: number, private open: (system: SystemData) => void) {
    super(screen, host);
    this.show(cursor, false);
  }

  protected get defaultPrimary() {
    return "carousel";
  }

  private static staticImage(system: SystemData) {
    const view = system.esde().view("system");
    const element = [...view?.elements ?? []].sort(([a], [b]) => a < b ? -1 : 1).find(([, item]) => primaries.has(item.type))?.[1];
    return element?.string("staticImage") ?? "";
  }

  private show(cursor: number, keep: boolean) {
    const system = this.systems[cursor];
    const theme = system.esde();
    this.build(theme.view("system"), theme.view("all"), keep);
    if (!keep) this.primary?.setEntries(this.systems.map(item => ({ name: item.fullName, image: () => EsdeSystemView.staticImage(item) })), cursor);
    this.picks.clear();
    this.update(this.data(system));
    void this.pick(system, theme);
  }

  private data(system: SystemData): EsdeData {
    const only = this.picks.size === 1 ? [...this.picks.values()][0] : undefined;
    return { system, game: null, count: system.count, selector: (name, entry) => (this.picks.get(name) ?? only)?.[entry] ?? null };
  }

  private static selection(games: GameData[], selection: string) {
    const played = (key: string) => games.filter(game => game.number(key) > 0).sort((a, b) => b.number(key) - a.number(key));
    if (selection === "lastplayed") return played("play.last");
    if (selection === "mostplayed") return played("play.count");
    return [...games].sort(() => Math.random() - 0.5);
  }

  refreshed() {
    const system = this.systems[this.cursor];
    if (system) this.update(this.data(system));
  }

  private async pick(system: SystemData, theme: EsdeTheme) {
    const selectors = [...theme.view("system")?.elements ?? []].filter(([, element]) => element.type === "gameselector");
    if (!selectors.length) return;
    const revision = ++this.revision;
    const games = await system.games();
    const picks = new Map<string, GameData[]>();
    for (const [key, element] of selectors) {
      const count = Math.max(1, Math.min(30, element.number("gameCount", 1)));
      const pool = EsdeSystemView.selection(games, element.string("selection", "random"));
      picks.set(key.slice("gameselector_".length), pool.slice(0, count));
    }
    await Promise.all([...picks.values()].flat().map(game => game.load()));
    if (revision !== this.revision) return;
    this.picks = picks;
    this.update(this.data(system));
  }

  protected prompts(): readonly HelpPrompt[] {
    return [[this.primary?.vertical ? "up/down" : "left/right", "choose"], ["a", "select"], ["start", "menu"]];
  }

  handle(action: string, direction?: string) {
    if (action === "activate") {
      this.play("select");
      this.open(this.systems[this.cursor]);
      return true;
    }
    if (action !== "move" || !this.primary) return false;
    if (this.primary.move(direction ?? "")) {
      this.play("systembrowse");
      this.show(this.primary.cursor, true);
    }
    return true;
  }
}

export class EsdeGamelistView extends EsdeView {
  private games: GameData[] = [];
  private revision = 0;

  constructor(screen: Screen, host: HTMLElement, private system: SystemData, cursor: number, private actions: { back: () => void; launch: (game: GameData) => void }) {
    super(screen, host);
    this.apply(system.esde());
    void system.filtered().then(games => {
      this.games = games;
      const trigger = this.trigger(system.esde());
      if (trigger) this.apply(system.esde(trigger));
      this.primary?.setEntries(games.map(game => ({ name: game.game.title, favorite: () => game.favorite, suspended: () => game.suspended, image: types => EsdeMedia.url(game, types), load: () => game.load() })), cursor);
      void this.select();
    });
  }

  private apply(theme: EsdeTheme) {
    this.build(theme.view("gamelist"), theme.view("all"), false);
    const byName = new Map(this.components.map(component => [component.name, component]));
    for (const field of this.components) {
      if (!(field instanceof EsdeText) || !field.string("metadata")) continue;
      const label = byName.get(`text_md_lbl_${field.string("metadata")}`);
      if (label instanceof EsdeText) field.followLabel(label);
    }
  }

  private trigger(theme: EsdeTheme) {
    const variant = theme.capabilities.variants.find(item => item.name === theme.variant);
    return variant?.overrides.find(override => {
      const keys = override.trigger === "noVideos" ? EsdeMedia.keys("video") : override.mediaTypes.flatMap(type => EsdeMedia.keys(type));
      return !this.games.some(game => keys.some(key => game.has(key)));
    })?.trigger ?? "";
  }

  protected prompts(): readonly HelpPrompt[] {
    const navigation = this.primary instanceof EsdeGrid ? "up/down/left/right" : this.primary?.vertical === false ? "left/right" : "up/down";
    return [[navigation, "choose"], ["a", "select"], ["b", "back"], ["y", "favorite"], ["x", "search"], ["start", "menu"]];
  }

  private async select() {
    const game = this.games[this.cursor];
    if (!game) return;
    const revision = ++this.revision;
    const data = { system: this.system, game, count: this.games.length };
    this.update(data);
    await game.load();
    if (revision === this.revision) this.update(data);
  }

  refreshed(game: GameData | null) {
    if (!game || !this.games.includes(game)) return;
    this.primary?.invalidate();
    if (game === this.games[this.cursor]) this.update({ system: this.system, game, count: this.games.length });
  }

  handle(action: string, direction?: string) {
    const primary = this.primary;
    if (action === "option" && this.games[this.cursor]) {
      this.play("favorite");
      void this.games[this.cursor].toggleFavorite();
    } else if (action === "back") {
      this.play("back");
      this.actions.back();
    } else if (action === "activate" && this.games[this.cursor]) {
      this.play("launch");
      this.actions.launch(this.games[this.cursor]);
    } else if (action === "move" && primary?.move(direction ?? "")) {
      this.play("scroll");
      void this.select();
    } else if ((action === "previous" || action === "next") && (primary instanceof EsdeGrid || primary instanceof EsdeTextList) && primary.page(action === "next" ? 1 : -1)) {
      this.play("scroll");
      void this.select();
    } else return action === "move";
    return true;
  }
}
