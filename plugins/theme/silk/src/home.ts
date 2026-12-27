import { android } from "@polymer-fe/frontend/platform";
import { bindPinch } from "@polymer-fe/frontend/pinch";
import { Glyph } from "./glyph";
import type { InputAction } from "@polymer-fe/frontend/navigation";
import { DeviceStatusMonitor } from "@polymer-fe/frontend/device-status";
import type { Tile } from "./library";
import { Dock, type Shortcut } from "./dock";
import { Effects } from "./effects";
import { HomeMotion } from "./home-motion";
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
  shortcut(name: Shortcut, slot?: number): void;
  edit(): void;
  info(): void;
  notifications(): void;
  zoom(delta: number): void;
};

export class Home {
  readonly node = document.createElement("div");
  private hero = this.element("hero");
  private paper = this.element("paper");
  private heading = this.element("heading surface");
  private caption = this.element("caption");
  private title = this.element("title");
  private subtitle = this.element("subtitle");
  private grid = this.element("grid");
  private strip = this.element("strip");
  private card = this.element("card surface");
  private pages = this.element("pages");
  private moving = this.element("moving surface");
  private stage = this.element("stage");
  private panel = this.element("panel");
  readonly effects: Effects;
  private positions: number[][] = [];
  private expanded = false;
  private roots: Tile[] = [];
  private parentIndex = 0;
  private rootPositions: number[][] = [];
  private visibleRoots: Tile[] = [];
  readonly clock = this.element("clock surface");
  private dockName = this.element("dock-name");
  private timer: number;
  private releaseStatus: () => void;
  private releasePinch: () => void;
  private onStatus: () => void;
  private dock: Dock;
  private layout: Layout;
  private motion: HomeMotion;
  private tiles: Tile[] = [];
  cursor = 0;
  private offset = 0;
  first = 0;
  private total = 0;
  private buttons: HTMLElement[] = [];

  constructor(private theme: Cocoon, private actions: Actions, private settings: Preferences) {
    this.node.className = "silk";
    theme.apply(this.node);
    this.motion = new HomeMotion(theme);
    let lastStep = 1;
    this.releasePinch = bindPinch(this.node, {
      change(scale) {
        const ratio = scale / lastStep;
        if (ratio < 0.7 || ratio > 1.3) {
          actions.zoom(ratio < 0.7 ? 1 : -1);
          lastStep = scale;
        }
      },
      end() { lastStep = 1; },
    });
    this.layout = new Layout(settings, window.innerWidth, window.innerHeight);
    const panel = this.panel;
    const wallpaper = theme.wallpaper();
    if (wallpaper) this.paper.append(this.wallpaper(wallpaper, "wallpaper"));
    panel.append(this.paper);
    this.effects = new Effects(theme, this.node, this.paper);
    this.dock = new Dock(theme, settings.dock, actions.shortcut, (name, index) => {
      const selected = this.buttons[this.cursor - this.offset];
      if (!!name !== this.node.hasAttribute("data-docked")) this.motion.select(name ? selected : undefined, name ? undefined : selected);
      this.node.toggleAttribute("data-docked", !!name);
      this.dockName.textContent = name ?? "";
      this.motion.caption(this.caption, name ?? this.current?.id ?? "");
      if (name) {
        actions.navigate();
        const shape = this.dock.node.getAttribute("data-shape")!;
        const radius = ({ SQUARE: 0, ROUNDED_SQUARE: 0.18, SQUIRCLE: 0.32 } as Record<string, number>)[shape] ?? 0.5;
        const { width, height, unit } = this.layout;
        const x = width / 2 + (index - 3) * 44 * unit;
        const y = theme.settings.dock_on_top === true ? 36 * unit : height - 36 * unit;
        this.effects.select([x, y, 16 * unit], unit, radius);
      } else this.focus();
    });
    const stage = this.stage;
    this.externalWallpaper();
    const bar = this.element("bar");
    this.heading.addEventListener("click", actions.back);
    this.clock.addEventListener("click", actions.notifications);
    const signal = this.element("signal");
    const power = this.element("power");
    const time = this.element("time");
    this.clock.append(Glyph.hint("R1"), signal, power, time);
    const status = DeviceStatusMonitor.shared();
    const renderStatus = () => {
      const { network, battery } = status.status;
      if (network) signal.replaceChildren(Glyph.icon(network.connected ? "wifi" : "no_internet", theme, network.connected));
      else signal.replaceChildren();
      if (battery) {
        const percent = 25 * Math.max(1, Math.ceil((battery.level ?? 1) * 4));
        power.replaceChildren(Glyph.icon(battery.charging ? "battery_charging" : "battery_" + percent, theme));
      } else power.replaceChildren();
    };
    this.onStatus = renderStatus;
    status.addEventListener("change", renderStatus);
    this.releaseStatus = status.retain();
    renderStatus();
    const tick = () => {
      const now = new Date();
      const hour = settings.clock24 ? String(now.getHours()).padStart(2, "0") : now.getHours() % 12 || 12;
      time.textContent = hour + ":" + String(now.getMinutes()).padStart(2, "0") + (settings.clock24 ? "" : now.getHours() < 12 ? " AM" : " PM");
    };
    tick();
    this.timer = setInterval(tick, 15000);
    bar.append(this.heading, this.clock);
    this.caption.append(this.subtitle, this.title, this.dockName);
    stage.append(this.hero, bar, this.caption);
    panel.append(this.card, this.strip, this.grid, this.pages, this.dock.node);
    this.node.append(panel, stage, this.moving);
    if (theme.settings.dock_on_top === true) this.node.setAttribute("data-dock-top", "");
    if (theme.settings.corner_hints !== false) {
      const back = this.element("back");
      back.append(Glyph.hint("X"), Glyph.icon("info", theme));
      back.addEventListener("click", actions.info);
      const menu = this.element("menu");
      menu.append(Glyph.hint("Y"), Glyph.icon("menu", theme));
      menu.addEventListener("click", actions.edit);
      panel.append(back, menu);
    }
  }

  private element(name: string, text = "") {
    const node = document.createElement("div");
    node.className = name;
    node.textContent = text;
    return node;
  }

  private externalWallpaper() {
    this.stage.querySelector(".external")?.remove();
    if (!this.layout.dual) return;
    const src = this.theme.wallpaper(true);
    if (src) this.stage.insertBefore(this.wallpaper(src, "wallpaper external"), this.stage.firstChild);
  }

  private wallpaper(src: string, name: string) {
    if (!/\.(mp4|webm|m4v)(?:[?#]|$)/i.test(src)) return this.image(src, name);
    const video = document.createElement("video");
    const main = name === "wallpaper";
    if (android && main) this.node.setAttribute("data-video", "");
    video.className = name;
    video.muted = true;
    video.setAttribute("loop", "");
    video.setAttribute("autoplay", "");
    video.addEventListener("error", () => {
      if (main) this.node.removeAttribute("data-video");
      const fallback = this.theme.wallpaper(!main, true);
      if (fallback) video.parentElement?.insertBefore(this.image(fallback, name), video);
      video.remove();
    });
    video.setAttribute("src", src);
    return video;
  }

  private image(src: string, name: string) {
    const image = document.createElement("img");
    image.className = name;
    image.setAttribute("src", src);
    return image;
  }

  resize() {
    const dual = this.layout.dual;
    this.layout = new Layout(this.settings, window.innerWidth, window.innerHeight);
    if (this.layout.dual !== dual) this.externalWallpaper();
    this.dock.focus(-1);
  }

  get current() {
    return this.tiles[this.cursor - this.offset];
  }

  range(index: number, reset: boolean, expanded = this.expanded) {
    const { offset: first, limit } = this.layout.range(index, reset ? 0 : this.first, reset ? Infinity : this.total, expanded);
    const { rows, pages, flow, docket, settings } = this.layout;
    const buffer = pages || flow || docket || settings.columns ? 0 : rows * 2;
    const offset = Math.max(0, first - buffer);
    return { first, offset, limit: first - offset + limit + buffer };
  }

  arrange(title?: string) {
    this.node.toggleAttribute("data-moving", !!title);
    this.moving.textContent = title ? title + "    ·    A  Place      B  Cancel" : "";
  }

  show(heading: string, tiles: Tile[], offset: number, total: number, cursor: number, roots: Tile[] = [], parent = 0, first = offset, scroll = false) {
    this.heading.replaceChildren(Glyph.hint("B"), Glyph.icon("back"), this.element("folder-name", heading));
    this.layout.apply(this.node);
    const single = this.layout.rows === 1 && !this.layout.dual && !this.layout.docket && this.settings.presentation !== "split";
    this.caption.className = single && this.layout.labels ? "caption surface" : "caption";
    this.caption.style.display = single && !this.layout.labels ? "none" : "";
    const buttons = tiles.map((tile, i) => {
      const index = offset + i;
      const old = index - this.offset;
      return scroll && this.tiles[old]?.id === tile.id ? this.buttons[old] : this.tile(tile, index);
    });
    this.buttons[this.cursor - this.offset]?.removeAttribute("data-selected");
    this.first = first;
    this.tiles = tiles;
    this.offset = offset;
    this.grid.style.left = first === offset ? "" : this.gutter + "px";
    this.total = total;
    this.expanded = !!heading;
    this.roots = roots;
    this.parentIndex = parent;
    this.node.toggleAttribute("data-expanded", this.expanded);
    this.showRoots();
    const size = this.layout.rows * this.layout.columns;
    this.pages.textContent = this.layout.pages && total > size ? (offset / size + 1) + " / " + Math.ceil(total / size) : "";
    if (scroll) {
      const keep = new Set(buttons);
      for (const button of this.buttons) if (!keep.has(button)) button.remove();
      buttons.forEach((button, i) => {
        if (this.grid.children[i] !== button) this.grid.insertBefore(button, this.grid.children[i] ?? null);
      });
    } else this.grid.replaceChildren(...buttons);
    this.buttons = buttons;
    this.select(cursor, true, !scroll);
  }

  private showRoots() {
    this.rootPositions = [];
    this.visibleRoots = [];
    this.strip.replaceChildren();
    const docket = this.layout.docket;
    if (!docket || !this.expanded) return;
    const start = Math.max(0, this.parentIndex - 1);
    this.visibleRoots = this.roots.slice(start, start + docket.columns + 2);
    this.rootPositions = this.visibleRoots.map((root, i) => {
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
      if (!root && this.cursor !== index && !this.node.hasAttribute("data-moving")) {
        this.actions.move(index);
        return;
      }
      this.actions.activate(tile, index);
    });
    const face = this.element("face");
    const art = this.artwork(tile, tile.folder ? "art folder-art" : "art");
    if (art) {
      if (tile.standalone) face.setAttribute("data-standalone", "");
      if (tile.banner) face.setAttribute("data-banner", "");
      if (tile.mask) art.style.setProperty("mask-image", 'url("' + tile.mask + '")');
      if (tile.overlay) {
        const frame = this.element("art frame");
        art.className = "framed";
        frame.append(art, this.image(tile.overlay, "overlay"));
        face.append(frame);
      } else face.append(art);
      if (!tile.art && tile.platform && tile.folder && this.settings.showTitles) {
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
    if (tile.favorite) {
      const badge = this.element("badge");
      badge.append(Icons.symbol("favorites"));
      face.append(badge);
    }
    button.append(face);
    return button;
  }

  private artwork(tile: Tile, style: string) {
    if (tile.art) return this.image(tile.art, style);
    if (tile.folder && tile.platform) return ConsoleFolder.render(tile.platform, style);
  }

  private get gutter() {
    const { gutter, rows, cell } = this.layout;
    return gutter - (this.first - this.offset) / rows * cell;
  }

  private focus() {
    const { rows, cell, gutter, top, tile, unit } = this.layout;
    const i = this.cursor - this.offset;
    const [x, y, r] = this.positions[i] ?? [gutter + (Math.floor(i / rows) + 0.5) * cell, top + (i % rows + 0.5) * cell, tile / 2];
    const shift = this.theme.settings.dock_on_top === true ? 52 * unit : 0;
    this.effects.select(this.current ? [x, y + shift, r] : undefined, unit);
  }

  select(index: number, rebuild = false, immediate = false) {
    const previous = this.buttons[this.cursor - this.offset];
    previous?.removeAttribute("data-selected");
    this.cursor = index;
    const next = this.buttons[index - this.offset];
    next?.setAttribute("data-selected", "");
    if (!immediate) this.motion.select(previous, next);
    const { docket, flow } = this.layout;
    const list = !!docket && this.expanded;
    if (rebuild || docket || flow) {
      const { rows, top, cell, tile } = this.layout;
      const gutter = this.gutter;
      this.positions = this.buttons.map((button, i) => docket || flow
        ? this.layout.place(button, list ? i : i + this.offset - index, list)
        : [gutter + (Math.floor(i / rows) + 0.5) * cell, top + (i % rows + 0.5) * cell, tile / 2, Math.abs(i + this.offset - index)]);
      const tiles = this.tiles.concat(this.visibleRoots);
      this.motion.place(this.layout, this.tiles, this.buttons, this.positions, this.first, (points, moving) => {
        this.effects.backdrop(this.layout, tiles, this.rootPositions.length ? points.concat(this.rootPositions) : points, moving || this.offset !== this.first);
      });
    }
    if (!this.node.hasAttribute("data-docked")) this.focus();
    this.motion.settle(() => this.showSelection(), immediate);
  }

  private showSelection() {
    const item = this.current;
    const { docket, dual, hero } = this.layout;
    this.effects.wallpaper(this.settings.presentation === "hero" ? item?.hero : undefined);
    if (docket) this.showCard(item);
    const preview = (dual || hero > 0) && this.node.getAttribute("data-hero") !== "NONE";
    const art = preview && item?.hero;
    this.hero.toggleAttribute("data-text", !item?.logo && !this.caption.classList.contains("surface"));
    this.hero.replaceChildren(...(art ? [this.image(art, "backdrop"), this.element("shade")] : []));
    this.subtitle.textContent = item?.subtitle ?? (this.expanded ? "Empty collection" : "");
    this.title.textContent = item?.title ?? (this.expanded ? "No games" : "Loading library…");
    this.motion.caption(this.caption, item?.id ?? "");
    if (preview && item?.logo && !this.caption.classList.contains("surface")) {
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
    if (this.total && index !== this.cursor) {
      this.motion.settle();
      this.actions.move(index);
    }
  }

  preview() {
    const face = this.buttons[this.cursor - this.offset]?.querySelector(".face");
    if (!face) return;
    return { icon: face.cloneNode(true) as HTMLElement, origin: face.getBoundingClientRect() };
  }

  handle(action: InputAction) {
    if (action.type === "next" && action.origin === "controller") {
      this.actions.notifications();
      return true;
    }
    const { rows, docket } = this.layout;
    const row = this.cursor % rows;
    const end = row === rows - 1 || this.cursor === this.total - 1;
    const dockBelow = this.expanded ? this.cursor >= this.total - 1 : !this.current?.folder;
    const edge = docket ? (action.direction === "up" ? !this.expanded : dockBelow)
      : !this.total || (action.direction === "up" ? row === 0 : end);
    if (!this.node.hasAttribute("data-moving") && this.dock.handle(action, edge)) return true;
    if (action.type === "details") this.actions.info();
    else if (action.type === "option") this.actions.edit();
    else if (action.type === "back") this.actions.back();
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
    DeviceStatusMonitor.shared().removeEventListener("change", this.onStatus);
    this.releaseStatus();
    this.releasePinch();
    this.motion.dispose();
    this.effects.dispose();
    this.node.remove();
  }
}
