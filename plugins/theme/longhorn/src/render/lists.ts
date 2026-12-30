import { Color } from "@polymer-fe/theme-shell/color";
import { ThemeFiles } from "../theme/files";
import { ThemeElement } from "../theme/model";
import type { Binder } from "./binding";
import { Component, type Screen } from "./component";
import { ImageComponent } from "./image";

export type ListEntry = { name: string; folder: boolean; binder: Binder; load?: () => Promise<void> };

export class ItemComponent extends Component {
  readonly animatedScale: boolean;
  readonly animatedOpacity: boolean;
  private placement = { x: 0, y: 0, w: 0, h: 0 };

  constructor(screen: Screen, template: ThemeElement | undefined, name: string) {
    super(screen, "control", name);
    if (template) this.applyTheme(template);
    const events = ["activate", "deactivate", "scroll", ""];
    this.animatedScale = events.some(event => this.hasStoryboard(event, "scale"));
    this.animatedOpacity = events.some(event => this.hasStoryboard(event, "opacity"));
  }

  place(x: number, y: number, w: number, h: number) {
    const current = this.placement;
    if (current.x === x && current.y === y && current.w === w && current.h === h) return;
    this.placement = { x, y, w, h };
    this.invalidate();
  }

  protected geometry() {
    const { x, y, w, h } = this.placement;
    return { x, y, w, h, cw: w, ch: h };
  }

  activate(active: boolean) {
    if (this.select(active ? "activate" : "deactivate")) return;
    if (!active && this.select("scroll")) return;
    if (!this.select("")) this.deselect();
  }
}

export abstract class ListComponent extends Component {
  abstract readonly vertical: boolean;
  abstract step(action: string, direction?: string): boolean;
  protected entries: ListEntry[] = [];
  protected items = new Map<number, ItemComponent>();
  private thumb?: HTMLElement;
  private hideThumb?: ReturnType<typeof setTimeout>;
  private thumbPosition = -1;
  protected template: ThemeElement | undefined;
  cursor = 0;

  applyTheme(element: ThemeElement) {
    super.applyTheme(element);
    this.template = element.child("itemTemplate");
    if (!this.template && element.type === "gamecarousel") {
      this.template = ListComponent.artworkTemplate(this.string("imageSource", "marquee"), 1);
    }
  }

  static artworkTemplate(source: string, scale: number) {
    const template = new ThemeElement();
    template.type = "control";
    const image = new ThemeElement();
    image.type = "image";
    image.extra = 1;
    image.properties.set("pos", [0.5, 0.5]).set("origin", [0.5, 0.5]).set("maxSize", [scale, scale]);
    image.bindings.set("path", `{game:${source}}`);
    const label = new ThemeElement();
    label.type = "text";
    label.extra = 1;
    label.properties.set("pos", [0, 0]).set("size", [1, 1]).set("alignment", "center").set("color", 0xffffffff).set("fontSize", 0.025);
    label.bindings.set("text", `!exists({game:${source}}) ? {grid:label} : ""`);
    template.children.push(["image", image], ["label", label]);
    return template;
  }

  setEntries(entries: ListEntry[], cursor = 0) {
    this.items.forEach(item => { item.stop(false); item.node.remove(); });
    this.items.clear();
    this.entries = entries;
    this.cursor = Math.max(0, Math.min(cursor, entries.length - 1));
    this.invalidate();
  }

  get selected(): ListEntry | undefined {
    return this.entries[this.cursor];
  }

  suspend(active: boolean) {
    super.suspend(active);
    this.items.forEach(item => item.suspend(active));
  }

  protected scrollbar(position: number, page: number, total: number, vertical: boolean) {
    const color = this.number("scrollbarColor", 0);
    if (!color || page >= total) return this.thumb?.remove();
    const thumb = this.thumb ??= document.createElement("div");
    this.node.appendChild(thumb);
    const width = this.number("scrollbarSize", 0.008) * (vertical ? this.screen.width : this.screen.height);
    const corner = this.number("scrollbarCorner", 0.01) * this.screen.height;
    const alignment = this.string("scrollbarAlignment").toLowerCase();
    const side = vertical ? (/left|reversed/.test(alignment) ? "left" : "right") : (/top|reversed/.test(alignment) ? "top" : "bottom");
    const inset = alignment.includes("outer") ? -width - 2 : 0;
    const start = Math.max(0, Math.min(total - page, position)) / total * 100;
    const size = page / total * 100;
    const rect = vertical ? `top:${start}%;height:${size}%;width:${width}px` : `left:${start}%;width:${size}%;height:${width}px`;
    const opacity = position !== this.thumbPosition ? "1" : thumb.style.opacity;
    thumb.style.cssText = `position:absolute;z-index:999;${rect};${side}:${inset}px;background:${Color.css(color)};border-radius:${corner}px;opacity:${opacity}`;
    if (position === this.thumbPosition) return;
    this.thumbPosition = position;
    clearTimeout(this.hideThumb);
    this.hideThumb = setTimeout(() => { thumb.style.opacity = "0"; }, 1500);
  }

  stop(restore: boolean) {
    clearTimeout(this.hideThumb);
    this.items.forEach(item => item.stop(restore));
    super.stop(restore);
  }

  move(delta: number, wrap: boolean) {
    if (this.entries.length === 0) return false;
    const count = this.entries.length;
    const next = wrap ? ((this.cursor + delta) % count + count) % count : Math.max(0, Math.min(count - 1, this.cursor + delta));
    if (next === this.cursor) return false;
    this.items.get(this.cursor)?.activate(false);
    this.cursor = next;
    this.items.get(this.cursor)?.activate(true);
    const sound = this.string("scrollSound");
    if (sound) this.screen.play(sound);
    this.invalidate();
    return true;
  }

  protected item(index: number, template = this.template) {
    let item = this.items.get(index);
    if (item) return item;
    const entry = this.entries[index];
    item = new ItemComponent(this.screen, template, entry.name);
    item.parent = this;
    this.node.appendChild(item.node);
    this.refresh(index, item);
    item.activate(index === this.cursor);
    this.items.set(index, item);
    void entry.load?.().then(() => { if (this.items.get(index) === item) this.refresh(index); });
    return item;
  }

  refresh(index: number, item = this.items.get(index)) {
    const entry = this.entries[index];
    item?.bind(entry.binder.with({ kind: "grid", get: name => name === "label" || name === "name" ? entry.name : null }));
  }

  protected prune(visible: Set<number>) {
    for (const [index, item] of this.items) {
      if (visible.has(index)) continue;
      item.stop(false);
      item.node.remove();
      this.items.delete(index);
    }
  }
}

export class TextListComponent extends ListComponent {
  readonly vertical = true;
  private rows: HTMLElement[] = [];
  private selector = document.createElement("div");
  private texture = this.selector.appendChild(document.createElement("div"));

  constructor(screen: Screen, type: string, name: string) {
    super(screen, type, name);
    this.selector.style.position = "absolute";
    this.texture.style.cssText = "position:absolute;inset:0";
    this.node.appendChild(this.selector);
    this.node.style.overflow = "hidden";
  }

  step(action: string, direction = "") {
    const steps: Record<string, number> = { up: -1, down: 1, left: -10, right: 10 };
    const delta = action === "move" ? steps[direction] : action === "previous" ? -10 : action === "next" ? 10 : 0;
    return !!delta && this.move(delta, Math.abs(delta) === 1);
  }

  private rowHeight() {
    const lines = this.number("lines", 0);
    return lines > 0 ? this.box.h / lines : this.fontSize() * this.number("lineSpacing", 1.5);
  }

  private camera(row: number) {
    const total = row * this.entries.length;
    if (total <= this.box.h) return 0;
    return Math.max(0, Math.min(total - this.box.h, row * this.cursor + (row - this.box.h) / 2));
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    this.node.style.overflow = this.string("scrollbarAlignment").includes("outer") ? "visible" : "hidden";
    const row = this.rowHeight();
    if (row <= 0) return;
    const camera = this.camera(row);
    const first = Math.floor(camera / row), count = Math.ceil(this.box.h / row) + 1;
    const visible = new Set<number>();
    for (let index = first; index < Math.min(this.entries.length, first + count); index++) visible.add(index);
    this.paintSelector(row, this.cursor * row - camera);
    if (this.template) this.paintTemplates(visible, row, camera);
    else this.paintRows(visible, row, camera);
    this.scrollbar(camera / row, this.box.h / row, this.entries.length, true);
  }

  private paintSelector(row: number, y: number) {
    const style = this.selector.style;
    const height = this.state.has("selectorHeight") ? this.number("selectorHeight", 0) * this.screen.height : row;
    const image = this.string("selectorImagePath");
    const color = this.number("selectorColor", image ? 0xffffffff : 0x000000ff);
    const end = this.number("selectorColorEnd", color);
    style.left = "0"; style.width = `${this.box.w}px`;
    style.top = `${y + this.number("selectorOffsetY", 0) * (this.parent?.size[1] ?? this.screen.height)}px`; style.height = `${height}px`;
    style.display = this.entries.length && !this.template ? "" : "none";
    const tile = this.bool("selectorImageTile", false);
    ImageComponent.paintTexture(style, this.texture.style, {
      source: image ? ThemeFiles.url(image) : undefined, color, end, horizontal: this.string("selectorGradientType") === "horizontal",
      fill: tile ? "auto" : "100% 100%", repeat: tile ? "repeat" : "no-repeat", position: "0 0",
    });
  }

  private paintRows(visible: Set<number>, row: number, camera: number) {
    const indices = [...visible];
    while (this.rows.length < indices.length) {
      const element = document.createElement("div");
      element.style.cssText = "position:absolute;left:0;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;display:flex;flex-direction:column;justify-content:center";
      this.node.appendChild(element);
      this.rows.push(element);
    }
    const font = this.string("fontPath");
    const margin = this.number("horizontalMargin", 0) * (this.parent?.size[0] ?? this.screen.width);
    const upper = this.bool("forceUppercase", false);
    this.rows.forEach((element, slot) => {
      const index = indices[slot];
      const style = element.style;
      if (index === undefined) { style.display = "none"; return; }
      const entry = this.entries[index];
      style.display = "flex";
      style.top = `${index * row - camera}px`; style.height = `${row}px`;
      style.width = `${this.box.w - margin * 2}px`; style.left = `${margin}px`;
      style.fontFamily = `"${this.screen.font(font || "theme:///resources/ubuntu_condensed.ttf")}"`;
      style.fontSize = `${this.fontSize()}px`;
      style.textAlign = this.string("alignment", "center");
      const color = index === this.cursor ? this.number("selectedColor", 0xffffffff) : entry.folder ? this.number("secondaryColor", 0x00ff00ff) : this.number("primaryColor", 0x0000ffff);
      style.color = Color.css(color);
      this.glow(style);
      const text = upper ? entry.name.toUpperCase() : entry.name;
      if (element.textContent !== text) element.textContent = text;
    });
  }

  private paintTemplates(visible: Set<number>, row: number, camera: number) {
    this.prune(visible);
    for (const index of visible) this.item(index).place(0, index * row - camera, this.box.w, row);
  }
}

export class CarouselComponent extends ListComponent {
  private camera = 0;
  private from = 0;
  private target = 0;
  private started = 0;
  private animating = false;
  private frame = 0;

  stop(restore: boolean) {
    cancelAnimationFrame(this.frame);
    this.animating = false;
    super.stop(restore);
  }

  get vertical() {
    return this.string("type", this.name === "systemcarousel" ? "horizontal" : "vertical").startsWith("vertical");
  }

  step(action: string, direction = "") {
    if (action !== "move") return false;
    const delta = this.vertical ? { up: -1, down: 1 }[direction] : { left: -1, right: 1 }[direction];
    return !!delta && this.move(delta, true);
  }

  setEntries(entries: ListEntry[], cursor = 0) {
    super.setEntries(entries, cursor);
    this.camera = this.target = this.from = this.cursor;
  }

  move(delta: number, wrap: boolean) {
    const previous = this.cursor;
    if (!super.move(delta, wrap)) return false;
    const count = this.entries.length;
    let target = wrap ? this.target + delta : this.cursor;
    if (Math.abs(target - this.camera) > count) target -= Math.sign(delta) * count;
    this.from = this.camera;
    this.target = target;
    this.started = performance.now();
    if (previous !== this.cursor && !this.animating) this.tick();
    for (const [index, item] of this.items) if (index !== this.cursor && index !== previous) item.select("scroll");
    return true;
  }

  private tick = () => {
    const speed = Math.max(1, this.number("transitionSpeed", 500));
    const t = Math.min(1, (performance.now() - this.started) / speed);
    const eased = 1 - (1 - t) ** 3;
    this.camera = this.from + (this.target - this.from) * eased;
    this.animating = t < 1;
    if (!this.animating) {
      const count = this.entries.length;
      this.camera = ((this.target % count) + count) % count;
      this.target = this.camera;
    }
    this.invalidate();
    if (this.animating) this.frame = requestAnimationFrame(this.tick);
  };

  private metrics() {
    const logo = this.pair("logoSize") ?? [0.25, 0.155];
    const size: [number, number] = [logo[0] * this.screen.width, logo[1] * this.screen.height];
    const type = this.string("type", this.name === "systemcarousel" ? "horizontal" : "vertical");
    const count = Math.max(1, Math.round(this.number("maxLogoCount", 3)));
    const vertical = this.vertical;
    const wheel = type.endsWith("wheel");
    const spacing = wheel ? 0 : (vertical ? this.box.h : this.box.w) / count;
    const alignment = this.string("logoAlignment");
    const ax = vertical && alignment === "left" ? 0 : vertical && alignment === "right" ? 1 : 0.5;
    const ay = !vertical && alignment === "top" ? 0 : !vertical && alignment === "bottom" ? 1 : 0.5;
    const [px, py] = this.pair("logoPos") ?? [-1, -1];
    const x = px >= 0 ? px * this.screen.width + ax * size[0] : (this.box.w - size[0] * 0.2) * ax + size[0] * 0.1;
    const y = py >= 0 ? py * this.screen.height + ay * size[1] : (this.box.h - size[1] * 0.2) * ay + size[1] * 0.1;
    return { size, wheel, count, vertical, spacing, scale: this.number("logoScale", 1.2), ax, ay, x, y };
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    const color = this.number("color", 0);
    const end = this.number("colorEnd", color);
    this.node.style.background = end === color ? Color.css(color) : `linear-gradient(${this.string("gradientType") === "horizontal" ? "to right" : "to bottom"}, ${Color.css(color)}, ${Color.css(end)})`;
    if (this.entries.length === 0) return;
    const { size, wheel, count, vertical, spacing, scale, ax, ay, x, y } = this.metrics();
    const [rx, ry] = this.pair("logoRotationOrigin") ?? [-5, 0.5];
    const [w, h] = [size[0] * scale, size[1] * scale];
    this.node.style.overflow = "hidden";
    const shift = spacing * (scale - 1) * this.number("scaledLogoSpacing", 0) / 2;
    const half = Math.floor(count / 2) + (wheel ? 2 : 1);
    const slots = Math.min(half * 2 + 1, this.entries.length);
    const first = Math.round(this.camera - (slots - 1) / 2);
    const visible = new Set<number>();
    const minOpacity = Math.max(0, Math.min(1, this.number("minLogoOpacity", 0.5)));
    for (let slot = first; slot < first + slots; slot++) {
      const index = ((slot % this.entries.length) + this.entries.length) % this.entries.length;
      visible.add(index);
      const distance = slot - this.camera;
      const factor = Math.min(scale, Math.max(1, 1 + (scale - 1) * (1 - Math.abs(distance)))) / scale;
      const item = this.item(index);
      const along = distance * spacing + shift * Math.max(-1, Math.min(1, distance));
      item.place(x - w * ax + (vertical ? 0 : along), y - h * ay + (vertical ? distance * spacing : 0), w, h);
      item.set("scaleOrigin", [ax, ay]);
      if (!item.animatedScale) item.set("scale", factor);
      if (!item.animatedOpacity) item.set("opacity", minOpacity + (1 - minOpacity) * Math.max(0, 1 - Math.abs(distance)));
      if (wheel) {
        item.set("rotationOrigin", [ax + (rx - ax) * factor, ay + (ry - ay) * factor]);
        item.set("rotation", this.number("logoRotation", 7.5) * distance);
      }
      item.set("zIndex", index === this.cursor ? 1 : 0);
    }
    this.prune(visible);
    const ordered = [...this.items.values()].sort((a, b) => a.zIndex - b.zIndex);
    ordered.forEach(item => this.node.appendChild(item.node));
  }
}
