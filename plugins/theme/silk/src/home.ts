import type { InputAction } from "@polymer-fe/frontend/navigation";
import type { Tile } from "./library";
import { Dock, type Shortcut } from "./dock";
import { Effects } from "./effects";
import { Layout } from "./layout";
import { Icons } from "./icons";
import { ConsoleFolder } from "./platforms";
import type { Preferences } from "./preferences";
import type { Cocoon } from "./theme";
import "./silk.css";

type Actions = {
  navigate(): void;
  activate(tile: Tile, index: number): void;
  back(): void;
  move(index: number): void;
  shortcut(name: Shortcut): void;
  edit(): void;
  sort(): void;
  search(): void;
};

export class Home {
  readonly node = document.createElement("div");
  private hero = this.element("hero");
  private paper = this.element("paper");
  private heading = this.element("heading surface");
  private title = this.element("title");
  private subtitle = this.element("subtitle");
  private grid = this.element("grid");
  private strip = this.element("strip");
  private card = this.element("card surface");
  private pages = this.element("pages");
  private tools = this.element("tools surface");
  private sortLabel = this.element("sort-label");
  private moving = this.element("moving surface");
  private stage = this.element("stage");
  private panel = this.element("panel");
  readonly effects: Effects;
  private positions: number[][] = [];
  private expanded = false;
  private roots: Tile[] = [];
  private parentIndex = 0;
  private rootPositions: number[][] = [];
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

  constructor(private theme: Cocoon, private actions: Actions, private settings: Preferences) {
    this.node.className = "silk";
    theme.apply(this.node);
    this.layout = new Layout(settings, window.innerWidth, window.innerHeight);
    const panel = this.panel;
    const wallpaper = theme.wallpaper();
    if (wallpaper) this.paper.append(this.image(wallpaper, "wallpaper"));
    panel.append(this.paper);
    this.effects = new Effects(theme, this.node, this.paper);
    this.dock = new Dock(theme, actions.shortcut, (name, index) => {
      this.node.toggleAttribute("data-docked", !!name);
      this.dockName.textContent = name ?? "";
      if (name) {
        actions.navigate();
        const shape = this.dock.node.getAttribute("data-shape")!;
        const radius = ({ SQUARE: 0, ROUNDED_SQUARE: 0.18, SQUIRCLE: 0.32 } as Record<string, number>)[shape] ?? 0.5;
        const { width, height, unit } = this.layout;
        const x = width / 2 + (index - 2) * 44 * unit;
        const y = theme.settings.dock_on_top === true ? 30 * unit : height - 30 * unit;
        this.effects.select([x, y, 15 * unit], unit, radius);
      } else this.focus();
    });
    const stage = this.stage;
    const external = theme.wallpaper(true);
    if (external) stage.append(this.image(external, "wallpaper external"));
    const bar = this.element("bar");
    this.heading.addEventListener("click", () => actions.shortcut("Themes"));
    this.clock.addEventListener("click", () => actions.shortcut("Main menu"));
    const tick = () => {
      const now = new Date();
      const hour = settings.clock24 ? String(now.getHours()).padStart(2, "0") : now.getHours() % 12 || 12;
      this.clock.textContent = hour + ":" + String(now.getMinutes()).padStart(2, "0") + (settings.clock24 ? "" : now.getHours() < 12 ? " AM" : " PM");
    };
    tick();
    this.timer = setInterval(tick, 15000);
    bar.append(this.heading, this.clock);
    const caption = this.element("caption");
    caption.append(this.subtitle, this.title, this.dockName);
    stage.append(this.hero, bar, caption);
    panel.append(this.card, this.strip, this.grid, this.pages, this.dock.node);
    for (const [icon, title, run] of [["search", "Search", actions.search], ["edit", "X  Edit", actions.edit], ["sort", "Y  Sort", actions.sort]] as const) {
      const button = this.element("tool");
      button.setAttribute("aria-label", title);
      button.append(Icons.symbol(icon));
      if (icon === "sort") button.append(this.sortLabel);
      if (icon === "edit") button.append(this.element("edit-label", title));
      button.addEventListener("click", run);
      this.tools.append(button);
    }
    this.node.append(panel, stage, this.moving);
    if (theme.settings.dock_on_top === true) this.node.setAttribute("data-dock-top", "");
    if (theme.settings.corner_hints !== false) {
      const back = this.element("back surface", "B  Back");
      back.addEventListener("click", actions.back);
      const menu = this.element("menu surface", "Start  Menu");
      menu.addEventListener("click", () => actions.shortcut("Main menu"));
      panel.append(back, menu);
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

  range(index: number, reset: boolean, expanded = this.expanded) {
    return this.layout.range(index, reset ? 0 : this.offset, reset ? Infinity : this.total, expanded);
  }

  arrange(title?: string) {
    this.node.toggleAttribute("data-moving", !!title);
    this.moving.textContent = title ? title + "    ·    A  Place      B  Cancel" : "";
  }

  show(heading: string, tiles: Tile[], offset: number, total: number, cursor: number, roots: Tile[] = [], parent = 0, order = "Manual") {
    this.heading.textContent = heading || this.theme.name;
    this.layout.apply(this.node);
    this.sortLabel.textContent = "Y  " + order;
    const tools = this.layout.docket && !this.layout.dual ? this.panel : this.stage;
    if (this.tools.parentElement !== tools) tools.append(this.tools);
    this.tiles = tiles;
    this.offset = offset;
    this.total = total;
    this.expanded = !!heading;
    this.roots = roots;
    this.parentIndex = parent;
    this.node.toggleAttribute("data-expanded", this.expanded);
    this.showRoots();
    const size = this.layout.rows * this.layout.columns;
    this.pages.textContent = this.layout.pages && total > size ? (offset / size + 1) + " / " + Math.ceil(total / size) : "";
    this.buttons = tiles.map((tile, i) => this.tile(tile, offset + i));
    this.grid.replaceChildren(...this.buttons);
    this.select(cursor);
  }

  private showRoots() {
    this.rootPositions = [];
    this.strip.replaceChildren();
    const docket = this.layout.docket;
    if (!docket || !this.expanded) return;
    const start = Math.max(0, this.parentIndex - 1);
    const visible = this.roots.slice(start, start + docket.columns + 2);
    this.rootPositions = visible.map((root, i) => {
      const index = start + i;
      const button = this.tile(root, index, true);
      button.toggleAttribute("data-parent", index === this.parentIndex);
      this.strip.append(button);
      return docket.place(button, index - this.parentIndex, false);
    });
  }

  private tile(tile: Tile, index: number, root = false) {
    const button = this.element("tile");
    button.setAttribute("aria-label", tile.title);
    button.addEventListener("contextmenu", event => {
      event.preventDefault();
      if (!root) {
        this.dock.focus(-1);
        this.select(index);
        this.actions.edit();
      }
    });
    button.addEventListener("click", () => {
      this.dock.focus(-1);
      if (!root) this.select(index);
      this.actions.activate(tile, index);
    });
    const face = this.element("face");
    const art = this.artwork(tile, tile.folder ? "art folder-art" : "art");
    if (art) {
      if (!tile.art) face.setAttribute("data-console", "");
      if (tile.mask) art.style.setProperty("mask-image", 'url("' + tile.mask + '")');
      face.append(art);
      if (tile.platform && tile.folder && this.settings.showTitles && !this.layout.labels) {
        face.setAttribute("data-named", "");
        face.append(this.element("label", tile.title));
      }
    } else {
      const symbol = this.element("symbol");
      symbol.setAttribute("data-icon", tile.symbol);
      symbol.append(Icons.symbol(tile.symbol));
      face.append(symbol);
      face.append(this.element("label", tile.title));
    }
    if (tile.overlay) face.append(this.image(tile.overlay, "overlay"));
    if (tile.favorite) {
      const badge = this.element("badge");
      badge.append(Icons.symbol("favorites"));
      face.append(badge);
    }
    button.append(face);
    if (this.layout.labels && art) button.append(this.element("legend", tile.title));
    return button;
  }

  private artwork(tile: Tile, style: string) {
    if (tile.art) return this.image(tile.art, style);
    if (tile.folder && tile.platform) return ConsoleFolder.render(tile.platform, style);
  }

  private focus() {
    const { rows, cell, gutter, top, tile, unit } = this.layout;
    const i = this.cursor - this.offset;
    const [x, y, r] = this.positions[i] ?? [gutter + (Math.floor(i / rows) + 0.5) * cell, top + (i % rows + 0.5) * cell, tile / 2];
    const shift = this.theme.settings.dock_on_top === true ? 52 * unit : 0;
    this.effects.select(this.current ? [x, y + shift, r] : undefined, unit);
  }

  select(index: number) {
    this.buttons[this.cursor - this.offset]?.removeAttribute("data-selected");
    this.cursor = index;
    this.buttons[index - this.offset]?.setAttribute("data-selected", "");
    const { docket, flow, dual, hero } = this.layout;
    const list = !!docket && this.expanded;
    this.positions = docket || flow ? this.buttons.map((button, i) =>
      this.layout.place(button, list ? i : i + this.offset - index, list)) : [];
    const wallpaper = this.settings.presentation === "hero" ? this.current?.hero : undefined;
    this.effects.backdrop(this.layout, this.tiles.length, this.positions.concat(this.rootPositions), index - this.offset, wallpaper);
    if (!this.node.hasAttribute("data-docked")) this.focus();
    const item = this.current;
    if (docket) this.showCard(item);
    const preview = (dual || hero > 0) && this.node.getAttribute("data-hero") !== "NONE";
    const art = preview && item?.hero;
    this.hero.toggleAttribute("data-text", !item?.logo);
    this.hero.replaceChildren(...(art ? [this.image(art, "backdrop"), this.element("shade")] : []));
    this.subtitle.textContent = item?.subtitle ?? (this.expanded ? "Empty collection" : "");
    this.title.textContent = item?.title ?? (this.expanded ? "No games" : "Loading library…");
    if (preview && item?.logo) {
      const logo = this.image(item.logo, "logo");
      logo.style.width = this.theme.number(item.folder ? "hero_folder_logo_scale" : "hero_logo_scale", 0.6, 0.1) * 100 + "%";
      this.title.replaceChildren(logo);
    }
  }

  private showCard(item?: Tile) {
    const hero = this.node.getAttribute("data-hero") !== "NONE" && item?.hero;
    const art = hero ? this.image(hero, "cover") : item && this.artwork(item, "icon");
    const info = this.element("info");
    info.append(this.element("category", item?.subtitle ?? this.heading.textContent ?? ""),
      this.element("name", item?.title ?? "No games"));
    if (item?.description) info.append(this.element("description", item.description));
    if (item?.folder) info.append(this.element("prompt", "↓  Open folder"));
    this.card.replaceChildren(...(art ? [art] : []), info);
  }

  private navigate(direction: string) {
    const { docket } = this.layout;
    if (this.node.hasAttribute("data-moving")) {
      const index = this.layout.move(this.cursor, this.total, direction, this.expanded);
      if (index !== this.cursor) this.actions.move(index);
      return;
    }
    if (docket && this.expanded && direction === "up" && !this.cursor) return this.actions.back();
    if (docket && !this.expanded && direction === "down" && this.current?.folder) return this.actions.activate(this.current, this.cursor);
    if (docket && this.expanded && (direction === "left" || direction === "right")) {
      const index = this.parentIndex + (direction === "left" ? -1 : 1);
      if (this.roots[index]) this.actions.activate(this.roots[index], index);
      return;
    }
    const index = this.layout.move(this.cursor, this.total, direction, this.expanded);
    if (this.total && index !== this.cursor) this.actions.move(index);
  }

  handle(action: InputAction) {
    const { rows, docket } = this.layout;
    const row = this.cursor % rows;
    const end = row === rows - 1 || this.cursor === this.total - 1;
    const dockBelow = this.expanded ? this.cursor >= this.total - 1 : !this.current?.folder;
    const edge = docket ? (action.direction === "up" ? !this.expanded : dockBelow)
      : !this.total || (action.direction === "up" ? row === 0 : end);
    if (!this.node.hasAttribute("data-moving") && this.dock.handle(action, edge)) return true;
    if (action.type === "back") this.actions.back();
    else if (action.type === "activate" || action.type === "confirm") {
      if (this.current) this.actions.activate(this.current, this.cursor);
    } else {
      const key = action.type === "move" ? action.direction : action.type;
      if (!key) return false;
      this.navigate(key);
    }
    return true;
  }

  dispose() {
    clearInterval(this.timer);
    this.effects.dispose();
    this.node.remove();
  }
}
