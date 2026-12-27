import { Color } from "@polymer-fe/theme-shell/color";
import { ThemeFiles } from "../theme/files";
import { ThemeElement } from "../theme/model";
import type { Binder } from "./binding";
import { Component, type Screen } from "./component";
import { ImageComponent } from "./image";

export type ListEntry = { name: string; folder: boolean; binder: Binder; load?: () => Promise<void> };

export class ItemComponent extends Component {
  private placement = { x: 0, y: 0, w: 0, h: 0 };

  constructor(screen: Screen, template: ThemeElement | undefined, name: string) {
    super(screen, "control", name);
    if (template) this.applyTheme(template);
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
    if (!this.select(active ? "activate" : "deactivate")) this.select("");
  }
}

export abstract class ListComponent extends Component {
  abstract step(action: string, direction?: string): boolean;
  protected entries: ListEntry[] = [];
  protected items = new Map<number, ItemComponent>();
  protected template: ThemeElement | undefined;
  cursor = 0;

  applyTheme(element: ThemeElement) {
    super.applyTheme(element);
    this.template = element.child("itemTemplate");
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

  stop(restore: boolean) {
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

  protected item(index: number) {
    let item = this.items.get(index);
    if (item) return item;
    const entry = this.entries[index];
    item = new ItemComponent(this.screen, this.template, entry.name);
    item.parent = this;
    this.node.appendChild(item.node);
    const binder = entry.binder.with({ kind: "grid", get: name => name === "label" || name === "name" ? entry.name : null });
    item.bind(binder);
    item.activate(index === this.cursor);
    this.items.set(index, item);
    void entry.load?.().then(() => { if (this.items.get(index) === item) item.bind(binder); });
    return item;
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

  private fontSize() {
    return this.number("fontSize", 0.035) * Math.min(this.screen.width, this.screen.height);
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
    const row = this.rowHeight();
    if (row <= 0) return;
    const camera = this.camera(row);
    const first = Math.floor(camera / row), count = Math.ceil(this.box.h / row) + 1;
    const visible = new Set<number>();
    for (let index = first; index < Math.min(this.entries.length, first + count); index++) visible.add(index);
    this.paintSelector(row, this.cursor * row - camera);
    if (this.template) this.paintTemplates(visible, row, camera);
    else this.paintRows(visible, row, camera);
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
    let target = this.cursor;
    if (Math.abs(target + count - this.camera) < Math.abs(target - this.camera)) target += count;
    if (Math.abs(target - count - this.camera) < Math.abs(target - this.camera)) target -= count;
    this.from = this.camera;
    this.target = target;
    this.started = performance.now();
    if (previous !== this.cursor && !this.animating) this.tick();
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
    if (this.animating) requestAnimationFrame(this.tick);
  };

  private metrics() {
    const logo = this.pair("logoSize") ?? [0.25, 0.155];
    const size: [number, number] = [logo[0] * this.screen.width, logo[1] * this.screen.height];
    const type = this.string("type", this.name === "systemcarousel" ? "horizontal" : "vertical");
    const count = Math.round(this.number("maxLogoCount", 3));
    const vertical = this.vertical;
    const spacing = type.endsWith("wheel") ? 0 : vertical ? (this.box.h - size[1] * count) / count + size[1] : (this.box.w - size[0] * count) / count + size[0];
    return { size, type, count, vertical, spacing, scale: this.number("logoScale", 1.2) };
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    const color = this.number("color", 0);
    const end = this.number("colorEnd", color);
    this.node.style.background = end === color ? Color.css(color) : `linear-gradient(${this.string("gradientType") === "horizontal" ? "to right" : "to bottom"}, ${Color.css(color)}, ${Color.css(end)})`;
    if (this.entries.length === 0) return;
    const { size, type, count, vertical, spacing, scale } = this.metrics();
    const center = Math.round(this.camera);
    const half = Math.floor(Math.min(count, this.entries.length) / 2) + 1;
    const visible = new Set<number>();
    const minOpacity = Math.max(0, Math.min(1, this.number("minLogoOpacity", 0.5)));
    for (let slot = center - half; slot <= center + half; slot++) {
      const index = ((slot % this.entries.length) + this.entries.length) % this.entries.length;
      if (visible.has(index)) continue;
      visible.add(index);
      const distance = slot - this.camera;
      const x = vertical ? (this.box.w - size[0]) / 2 : (this.box.w - size[0]) / 2 + distance * spacing;
      const y = vertical ? (this.box.h - size[1]) / 2 + distance * spacing : (this.box.h - size[1]) / 2;
      const factor = Math.min(scale, Math.max(1, 1 + (scale - 1) * (1 - Math.abs(distance)))) / scale;
      const item = this.item(index);
      const [w, h] = [size[0] * scale, size[1] * scale];
      item.place(x + size[0] / 2 - w / 2, y + size[1] / 2 - h / 2, w, h);
      item.set("scale", factor);
      item.set("opacity", minOpacity + (1 - minOpacity) * Math.max(0, 1 - Math.abs(distance)));
      if (type.endsWith("wheel")) item.set("rotation", this.number("logoRotation", 7.5) * distance);
      item.set("zIndex", index === this.cursor ? 1 : 0);
    }
    this.prune(visible);
    const ordered = [...this.items.values()].sort((a, b) => a.zIndex - b.zIndex);
    ordered.forEach(item => this.node.appendChild(item.node));
  }
}

export class ImageGridComponent extends ListComponent {
  private camera = 0;

  applyTheme(element: ThemeElement) {
    super.applyTheme(element);
    if (!this.template) this.template = ImageGridComponent.fallbackTemplate(this.string("imageSource", "thumbnail"));
  }

  private static fallbackTemplate(source: string) {
    const template = new ThemeElement();
    template.type = "control";
    const image = new ThemeElement();
    image.type = "image";
    image.extra = 1;
    image.properties.set("pos", [0.5, 0.5]).set("origin", [0.5, 0.5]).set("maxSize", [0.9, 0.9]);
    image.bindings.set("path", `{game:${source}}`);
    const label = new ThemeElement();
    label.type = "text";
    label.extra = 1;
    label.properties.set("pos", [0, 0]).set("size", [1, 1]).set("alignment", "center").set("color", 0xffffffff).set("fontSize", 0.025);
    label.bindings.set("text", `!exists({game:${source}}) ? {grid:label} : ""`);
    template.children.push(["image", image], ["label", label]);
    return template;
  }

  get vertical() {
    return this.string("scrollDirection", "vertical") !== "horizontal";
  }

  private grid() {
    const layout = this.pair("autoLayout") ?? [4, 3];
    const proportion = this.number("cellProportion", 1) || 1;
    const ratio = this.box.h ? this.box.w / this.box.h : 16 / 9;
    const columns = Math.max(1, layout[0] || Math.round(layout[1] * ratio / proportion));
    const rows = Math.max(1, layout[1] || Math.round(layout[0] / ratio * proportion));
    const margin = this.pair("margin") ?? [0, 0];
    const [mx, my] = margin.map((value, axis) => Math.abs(value) < 1 ? value * (axis ? this.screen.height : this.screen.width) : value);
    const width = (this.box.w - mx * (columns - 1)) / columns;
    const height = (this.box.h - my * (rows - 1)) / rows;
    return { columns, rows, mx, my, width, height };
  }

  step(action: string, direction = "") {
    const { columns, rows } = this.grid();
    if (action === "previous") return this.move(-columns * rows, false);
    if (action === "next") return this.move(columns * rows, false);
    if (action !== "move") return false;
    const across = this.vertical ? columns : rows;
    const steps: Record<string, number> = this.vertical
      ? { left: -1, right: 1, up: -across, down: across }
      : { up: -1, down: 1, left: -across, right: across };
    return this.move(steps[direction] ?? 0, false);
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    if (this.entries.length === 0) return;
    const { columns, rows, mx, my, width, height } = this.grid();
    const across = this.vertical ? columns : rows, along = this.vertical ? rows : columns;
    const line = Math.floor(this.cursor / across);
    const lines = Math.ceil(this.entries.length / across);
    const centered = this.bool("centerSelection", false);
    const first = centered ? line - Math.floor(along / 2) : Math.min(Math.max(this.camera, line - along + 1), line);
    this.camera = Math.max(0, Math.min(first, Math.max(0, lines - along)));
    const visible = new Set<number>();
    const zoom = this.number("autoLayoutSelectedZoom", 1);
    for (let index = this.camera * across; index < Math.min(this.entries.length, (this.camera + along) * across); index++) {
      visible.add(index);
      const offset = Math.floor(index / across) - this.camera, cross = index % across;
      const [column, row] = this.vertical ? [cross, offset] : [offset, cross];
      const item = this.item(index);
      item.place(column * (width + mx), row * (height + my), width, height);
      item.set("scaleOrigin", [0.5, 0.5]);
      item.set("scale", index === this.cursor ? zoom : 1);
      item.set("zIndex", index === this.cursor ? 1 : 0);
    }
    this.prune(visible);
    [...this.items.values()].sort((a, b) => a.zIndex - b.zIndex).forEach(item => this.node.appendChild(item.node));
  }
}
