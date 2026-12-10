import type { GameData, SystemData } from "../data/library";
import { Binder, GlobalBinding } from "../render/binding";
import type { Screen } from "../render/component";
import type { HelpPrompt } from "../render/help";
import { ImageGridComponent, type ListComponent } from "../render/lists";
import { View } from "./view";

const labels: Readonly<Record<string, string>> = {
  md_lbl_rating: "Rating: ", md_lbl_releasedate: "Released: ", md_lbl_developer: "Developer: ", md_lbl_publisher: "Publisher: ",
  md_lbl_genre: "Genre: ", md_lbl_players: "Players: ", md_lbl_lastplayed: "Last played: ", md_lbl_playcount: "Times played: ",
  md_lbl_gametime: "Game time: ",
};

const textFields: Readonly<Record<string, string>> = {
  md_developer: "developer", md_publisher: "publisher", md_genre: "genre", md_players: "players", md_description: "desc", md_name: "name",
};

const builtins = new Set(["background", "gamelist", "gamegrid", "logo", "help"]);

export class GamelistView extends View {
  private list: ListComponent | null = null;
  private games: GameData[] = [];
  private revision = 0;

  constructor(screen: Screen, host: HTMLElement, private system: SystemData, viewName: string, cursor: number, private actions: { back: () => void; launch: (game: GameData) => void }) {
    super(screen, host);
    const theme = system.theme();
    const view = [viewName, theme.defaultView, "detailed", "basic"].map(name => theme.view(name)).find(view => view);
    if (!view) return;
    const hasLogo = !!view.element("logo")?.string("path");
    this.build(view, (name, element) => element.extra > 0 || builtins.has(name)
      || (name === "logoText" && !hasLogo) || (name.startsWith("md_") && element.has("pos")), theme.view("screen"));
    for (const [name, label] of Object.entries(labels)) this.components.get(name)?.set("text", label);
    this.components.get("logoText")?.set("text", system.fullName);
    this.list = (this.components.get("gamegrid") ?? this.components.get("gamelist")) as ListComponent | undefined ?? null;
    void system.filtered().then(games => {
      this.games = games;
      this.list?.setEntries(games.map(game => ({ name: game.game.title, folder: false, binder: this.binder(game), load: () => game.load() })), cursor);
      void this.select();
    });
  }

  get cursor() {
    return this.list?.cursor ?? 0;
  }

  protected prompts(): readonly HelpPrompt[] {
    return [[this.list instanceof ImageGridComponent ? "up/down/left/right" : "up/down", "choose"], ["a", "launch"], ["b", "back"], ["y", "favorite"], ["x", "search"], ["start", "menu"]];
  }

  private binder(game: GameData) {
    return new Binder([game, this.system, new GlobalBinding(this.screen)]);
  }

  private async select() {
    const game = this.games[this.cursor];
    if (!game) return;
    const revision = ++this.revision;
    this.apply(game);
    await game.load();
    if (revision === this.revision) this.apply(game);
  }

  private apply(game: GameData) {
    const set = (name: string, property: string, value: string | number) => this.components.get(name)?.set(property, value);
    const media = (key: string) => String(game.get(key) ?? "");
    set("md_image", "path", media("image"));
    set("md_thumbnail", "path", media("thumbnail"));
    set("md_marquee", "path", media("marquee"));
    set("md_video", "snapshot", media("image"));
    set("md_rating", "value", Number(game.get("rating") ?? 0));
    set("md_releasedate", "value", media("releasedate"));
    set("md_lastplayed", "value", media("lastplayed"));
    set("md_playcount", "text", media("playcount"));
    set("md_gametime", "text", media("gametime"));
    for (const [name, field] of Object.entries(textFields)) set(name, "text", media(field));
    const binder = this.binder(game);
    this.components.forEach((component, name) => {
      if (component.extra || name.startsWith("md_") && component.bindings.size) component.bind(binder);
    });
  }

  private step(action: string, direction?: string) {
    const list = this.list;
    if (!list) return false;
    if (list instanceof ImageGridComponent) {
      if (action === "move") return list.moveDirection(direction ?? "");
      return action === "previous" ? list.page(-1) : action === "next" ? list.page(1) : false;
    }
    const steps: Record<string, number> = { up: -1, down: 1, left: -10, right: 10 };
    const delta = action === "move" ? steps[direction ?? ""] : action === "previous" ? -10 : action === "next" ? 10 : 0;
    return !!delta && list.move(delta, Math.abs(delta) === 1);
  }

  refreshed(game: GameData | null) {
    if (game && game === this.games[this.cursor]) this.apply(game);
  }

  handle(action: string, direction?: string) {
    if (action === "back") this.actions.back();
    else if (action === "option" && this.games[this.cursor]) void this.games[this.cursor].toggleFavorite();
    else if (action === "activate" && this.games[this.cursor]) this.actions.launch(this.games[this.cursor]);
    else if (this.step(action, direction)) void this.select();
    else return action === "move";
    return true;
  }
}
