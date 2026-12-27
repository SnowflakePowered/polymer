import type { InputAction } from "@polymer-fe/frontend/navigation";
import type { Tile } from "./library";
import type { Cocoon } from "./theme";
import "./silk.css";

type Actions = {
  activate(tile: Tile): void;
  back(): void;
  move(index: number): void;
  themes(): void;
};

export class Home {
  readonly node = document.createElement("div");
  private hero = this.element("hero");
  private heading = this.element("heading");
  private title = this.element("title");
  private subtitle = this.element("subtitle");
  private grid = this.element("grid");
  private page = this.element("page");
  private tiles: Tile[] = [];
  cursor = 0;
  offset = 0;
  private total = 0;
  private buttons: HTMLElement[] = [];

  constructor(private theme: Cocoon, private actions: Actions) {
    this.node.className = "silk";
    theme.apply(this.node);
    const wallpaper = theme.wallpaper();
    if (wallpaper) this.node.append(this.image(wallpaper, "wallpaper"));
    const bar = this.element("bar");
    this.heading.addEventListener("click", actions.back);
    const picker = this.element("picker", theme.name);
    picker.addEventListener("click", actions.themes);
    bar.append(this.heading, picker);
    const caption = this.element("caption");
    caption.append(this.subtitle, this.title);
    const footer = this.element("footer");
    footer.append(this.page);
    if (theme.settings.corner_hints !== false) footer.append(this.element("hints", "A  Select    B  Back    X / Shift  Themes    Start / F1  Menu"));
    this.node.append(this.hero, this.element("shade"), bar, caption, this.grid, footer);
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

  get columns() {
    return Math.max(2, Math.floor(window.innerWidth * 0.92 / (window.innerHeight * 0.224)));
  }

  get current() {
    return this.tiles[this.cursor - this.offset];
  }

  show(heading: string, tiles: Tile[], offset: number, total: number, cursor: number) {
    this.heading.textContent = heading;
    this.tiles = tiles;
    this.offset = offset;
    this.total = total;
    this.grid.style.gridTemplateColumns = "repeat(" + this.columns + ", 1fr)";
    this.buttons = tiles.map((tile, i) => this.tile(tile, offset + i));
    this.grid.replaceChildren(...this.buttons);
    this.select(cursor);
  }

  private tile(tile: Tile, index: number) {
    const button = this.element("tile");
    button.setAttribute("aria-label", tile.title);
    button.addEventListener("click", () => {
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
    this.hero.replaceChildren(...(item?.hero ? [this.image(item.hero, "backdrop")] : []));
    this.subtitle.textContent = item?.subtitle ?? "Empty collection";
    this.title.textContent = item?.title ?? "No games";
    if (item?.logo && this.node.getAttribute("data-hero") !== "NONE") {
      const logo = this.image(item.logo, "logo");
      logo.style.width = this.theme.number(item.folder ? "hero_folder_logo_scale" : "hero_logo_scale", 0.65, 0.1) * 100 + "%";
      this.title.replaceChildren(logo);
    }
    this.page.textContent = item ? (index + 1) + "   /   " + this.total : "No games in this folder";
  }

  handle(action: InputAction) {
    if (action.type === "back") this.actions.back();
    else if (action.type === "activate" || action.type === "confirm") {
      if (this.current) this.actions.activate(this.current);
    } else {
      const n = this.columns;
      const steps = { left: -1, right: 1, up: -n, down: n, previous: -2 * n, next: 2 * n };
      const key = action.type === "move" ? action.direction : action.type;
      if (!key || !(key in steps) || !this.total) return false;
      const index = Math.max(0, Math.min(this.total - 1, this.cursor + steps[key as keyof typeof steps]));
      if (index !== this.cursor) this.actions.move(index);
    }
    return true;
  }

  dispose() {
    this.node.remove();
  }
}
