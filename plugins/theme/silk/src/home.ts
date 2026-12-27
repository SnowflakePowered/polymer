import type { InputAction } from "@polymer-fe/frontend/navigation";
import type { Tile } from "./library";
import { Dock, type Shortcut } from "./dock";
import { Layout, type GridSettings } from "./layout";
import type { Cocoon } from "./theme";
import "./silk.css";

type Actions = {
  activate(tile: Tile): void;
  back(): void;
  move(index: number): void;
  shortcut(name: Shortcut): void;
};

export class Home {
  readonly node = document.createElement("div");
  private hero = this.element("hero");
  private heading = this.element("heading surface");
  private title = this.element("title");
  private subtitle = this.element("subtitle");
  private grid = this.element("grid");
  private clock = this.element("clock surface");
  private dockName = this.element("dock-name");
  private timer: number;
  private dock: Dock;
  private layout: Layout;
  private tiles: Tile[] = [];
  cursor = 0;
  offset = 0;
  private total = 0;
  private buttons: HTMLElement[] = [];

  constructor(private theme: Cocoon, private actions: Actions, private settings: GridSettings) {
    this.node.className = "silk";
    theme.apply(this.node);
    this.layout = new Layout(settings, window.innerWidth, window.innerHeight);
    this.dock = new Dock(theme, actions.shortcut, name => {
      this.node.toggleAttribute("data-docked", !!name);
      this.dockName.textContent = name ?? "";
    });
    const wallpaper = theme.wallpaper();
    if (wallpaper) this.node.append(this.image(wallpaper, "wallpaper"));
    const bar = this.element("bar");
    this.heading.addEventListener("click", () => actions.shortcut("Themes"));
    this.clock.addEventListener("click", () => actions.shortcut("Main menu"));
    const tick = () => {
      const now = new Date();
      this.clock.textContent = (now.getHours() % 12 || 12) + ":" + String(now.getMinutes()).padStart(2, "0") + (now.getHours() < 12 ? " AM" : " PM");
    };
    tick();
    this.timer = setInterval(tick, 15000);
    bar.append(this.heading, this.clock);
    const caption = this.element("caption");
    caption.append(this.subtitle, this.title, this.dockName);
    this.node.append(this.hero, bar, caption, this.grid, this.dock.node);
    if (theme.settings.dock_on_top === true) this.node.setAttribute("data-dock-top", "");
    if (theme.settings.corner_hints !== false) {
      const back = this.element("back surface", "B  Back");
      back.addEventListener("click", actions.back);
      const menu = this.element("menu surface", "Start  Menu");
      menu.addEventListener("click", () => actions.shortcut("Main menu"));
      this.node.append(back, menu);
    }
  }

  private element(name: string, text = "") {
    const node = document.createElement("div");
    node.className = name;
    node.textContent = text;
    return node;
  }

  private image(src: string, name: string) {
    const image = document.createElement("img");
    image.className = name;
    image.setAttribute("src", src);
    return image;
  }

  resize() {
    this.layout = new Layout(this.settings, window.innerWidth, window.innerHeight);
    this.dock.focus(-1);
  }

  get current() {
    return this.tiles[this.cursor - this.offset];
  }

  range(index: number, reset: boolean) {
    return this.layout.range(index, reset ? 0 : Math.floor(this.offset / this.layout.rows), reset ? Infinity : this.total);
  }

  show(heading: string, tiles: Tile[], offset: number, total: number, cursor: number) {
    this.heading.textContent = heading || this.theme.name;
    this.layout.apply(this.node);
    this.tiles = tiles;
    this.offset = offset;
    this.total = total;
    this.buttons = tiles.map((tile, i) => this.tile(tile, offset + i));
    this.grid.replaceChildren(...this.buttons);
    this.select(cursor);
  }

  private tile(tile: Tile, index: number) {
    const button = this.element("tile");
    button.setAttribute("aria-label", tile.title);
    button.addEventListener("click", () => {
      this.dock.focus(-1);
      this.select(index);
      this.actions.activate(tile);
    });
    const face = this.element("face");
    if (tile.art) {
      const art = this.image(tile.art, tile.folder ? "art folder-art" : "art");
      if (tile.mask) art.style.setProperty("mask-image", 'url("' + tile.mask + '")');
      face.append(art);
    } else {
      if (tile.folder) face.append(this.element("folder"));
      face.append(this.element("label", tile.title));
    }
    if (tile.overlay) face.append(this.image(tile.overlay, "overlay"));
    button.append(face);
    return button;
  }

  select(index: number) {
    this.buttons[this.cursor - this.offset]?.removeAttribute("data-selected");
    this.cursor = index;
    this.buttons[index - this.offset]?.setAttribute("data-selected", "");
    const item = this.current;
    const preview = this.layout.split && this.node.getAttribute("data-hero") !== "NONE";
    const art = preview && item?.hero;
    this.hero.toggleAttribute("data-text", !item?.logo);
    this.hero.replaceChildren(...(art ? [this.image(art, "backdrop"), this.element("shade")] : []));
    this.subtitle.textContent = item?.subtitle ?? "Empty collection";
    this.title.textContent = item?.title ?? "No games";
    if (preview && item?.logo) {
      const logo = this.image(item.logo, "logo");
      logo.style.width = this.theme.number(item.folder ? "hero_folder_logo_scale" : "hero_logo_scale", 0.6, 0.1) * 100 + "%";
      this.title.replaceChildren(logo);
    }
  }

  handle(action: InputAction) {
    const { rows } = this.layout;
    const row = this.cursor % rows;
    const end = row === rows - 1 || this.cursor === this.total - 1;
    if (this.dock.handle(action, !this.total || (action.direction === "up" ? row === 0 : end))) return true;
    if (action.type === "back") this.actions.back();
    else if (action.type === "activate" || action.type === "confirm") {
      if (this.current) this.actions.activate(this.current);
    } else {
      const key = action.type === "move" ? action.direction : action.type;
      if (!key || !this.total) return false;
      const index = this.layout.move(this.cursor, this.total, key);
      if (index !== this.cursor) this.actions.move(index);
    }
    return true;
  }

  dispose() {
    clearInterval(this.timer);
    this.node.remove();
  }
}
