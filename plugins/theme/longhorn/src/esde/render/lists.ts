import { Color } from "@polymer-fe/theme-shell/color";
import { ThemeFiles } from "../../theme/files";
import type { ThemeElement } from "../../theme/model";
import { Component } from "../../render/component";
import { ImageComponent, ImageInfo } from "../../render/image";
import type { Updatable } from "../data";
import { Marquee } from "../../render/marquee";
import { ESDE_FONT, EsdeText } from "./elements";

export type EsdeEntry = { name: string; favorite?: () => boolean; suspended?: () => boolean; image: (types: string) => string; load?: () => Promise<void> };

const INDICATORS: Readonly<Record<string, string>> = { symbols: "★ ", ascii: "* " };
const SUSPENDED: Readonly<Record<string, string>> = { symbols: "⏸ ", ascii: "|| " };

type Item = { node: HTMLElement; image: HTMLElement; text: HTMLElement };

/** The carousel, grid or textlist that the user navigates in an ES-DE view. */
export abstract class EsdePrimary extends Component implements Updatable {
  protected entries: EsdeEntry[] = [];
  protected target = 0;
  protected camera = 0;
  private started = 0;
  private from = 0;
  private animating = false;
  private loading = new Set<EsdeEntry>();
  cursor = 0;

  setEntries(entries: EsdeEntry[], cursor = 0) {
    this.entries = entries;
    this.cursor = this.target = this.camera = Math.max(0, Math.min(cursor, entries.length - 1));
    this.invalidate();
  }

  update() {}

  abstract move(direction: string): boolean;

  abstract get vertical(): boolean;

  protected get duration() {
    return 0;
  }

  protected step(delta: number, wrap: boolean) {
    const count = this.entries.length;
    if (!count) return false;
    let next = this.target + delta;
    if (!wrap) next = Math.max(0, Math.min(count - 1, next));
    if (next === this.target) return false;
    this.from = this.camera;
    this.target = next;
    this.cursor = ((next % count) + count) % count;
    this.started = performance.now();
    if (!this.duration) this.camera = this.target;
    else if (!this.animating) {
      this.animating = true;
      requestAnimationFrame(this.tick);
    }
    this.invalidate();
    return true;
  }

  private tick = () => {
    const t = Math.min(1, (performance.now() - this.started) / this.duration);
    this.camera = this.from + (this.target - this.from) * (1 - (1 - t) * (1 - t));
    this.animating = t < 1;
    this.invalidate();
    if (this.animating) requestAnimationFrame(this.tick);
  };

  protected image(entry: EsdeEntry) {
    const url = entry.image(this.string("imageType", "marquee"));
    if (!url && entry.load && !this.loading.has(entry)) {
      this.loading.add(entry);
      void entry.load().then(() => this.invalidate());
    }
    for (const source of [url, this.string("defaultImage")]) {
      if (!source) continue;
      const path = ThemeFiles.url(source);
      if (ImageInfo.size(path)?.[0] !== 0) return path;
    }
    return "";
  }

  protected createItem(parent: HTMLElement): Item {
    const node = document.createElement("div"), image = document.createElement("div"), text = document.createElement("div");
    node.style.cssText = "position:absolute;left:0;top:0";
    image.style.cssText = "position:absolute;background-repeat:no-repeat";
    text.style.cssText = "position:absolute;inset:0;display:flex;align-items:center;justify-content:center;text-align:center;overflow:hidden";
    node.append(image, text);
    parent.appendChild(node);
    return { node, image, text };
  }

  protected fit(url: string, w: number, h: number, fit: string, [ox, oy]: readonly [number, number]) {
    const natural = url ? ImageInfo.size(url) : undefined;
    if (url && !natural) void ImageInfo.load(url).then(() => this.invalidate());
    if (!natural || !natural[0] || fit !== "contain") return [0, 0, w, h];
    const scale = Math.min(w / natural[0], h / natural[1]);
    const [iw, ih] = [natural[0] * scale, natural[1] * scale];
    return [(w - iw) * ox, (h - ih) * oy, iw, ih];
  }

  protected artwork(node: HTMLElement, url: string, prefix: string, size: string, position: string, saturation = 1) {
    const style = node.style, color = this.number(`${prefix}Color`, 0xffffffff), end = this.number(`${prefix}ColorEnd`, color);
    const plain = color === end && Color.rgb(color) === 0xffffff;
    const source = url ? `url("${url}")` : "none";
    const direction = this.string(`${prefix}GradientType`, "horizontal") === "horizontal" ? "to right" : "to bottom";
    style.background = plain && url ? "" : color === end ? Color.css(color | 0xff) : `linear-gradient(${direction}, ${Color.css(color)}, ${Color.css(end)})`;
    style.opacity = color === end ? String(Color.alpha(color)) : "1";
    style.setProperty("mask-image", plain ? "none" : source);
    style.setProperty("mask-position", position);
    style.setProperty("mask-size", size);
    style.setProperty("mask-repeat", "no-repeat");
    const texture = (node.firstElementChild as HTMLElement | null ?? node.appendChild(document.createElement("div"))).style;
    const blend = plain ? "" : ";mix-blend-mode:multiply";
    const filter = saturation === 1 ? "" : `;filter:saturate(${saturation})`;
    texture.cssText = `position:absolute;inset:0;border-radius:inherit;background-repeat:no-repeat;background-image:${source};background-size:${size};background-position:${position}${blend}${filter}`;
  }

  protected paintItem(item: Item, entry: EsdeEntry, w: number, h: number, origin: readonly [number, number], selected: boolean, saturation: number) {
    const url = this.image(entry), fit = this.string("imageFit", "contain");
    const [x, y, iw, ih] = this.fit(url, w, h, fit, origin);
    const image = item.image.style, text = item.text.style;
    Object.assign(image, { left: `${x}px`, top: `${y}px`, width: `${iw}px`, height: `${ih}px`, display: url ? "" : "none" });
    const [cx, cy] = this.pair("imageCropPos") ?? [0.5, 0.5];
    const prefix = selected && this.state.has("imageSelectedColor") ? "imageSelected" : "image";
    if (url) this.artwork(item.image, url, prefix, fit === "cover" ? "cover" : "100% 100%", `${cx * 100}% ${cy * 100}%`, saturation);
    image.borderRadius = `${this.number("imageCornerRadius", 0) * this.screen.width}px`;
    text.display = url ? "none" : "flex";
    if (url) return;
    const color = selected && this.state.has("textSelectedColor") ? this.number("textSelectedColor", 0) : this.number("textColor", 0x000000ff);
    text.color = Color.css(color);
    text.backgroundColor = Color.css(this.number("textBackgroundColor", 0xffffff00));
    text.fontFamily = `"${this.screen.font(this.string("fontPath") || ESDE_FONT)}"`;
    text.fontSize = `${this.number("fontSize", 0.085) * Math.min(this.screen.width, this.screen.height) * this.number("textRelativeScale", 1)}px`;
    const label = EsdeText.letterCase(entry.name, this.string("letterCase", "uppercase"));
    if (item.text.textContent !== label) item.text.textContent = label;
  }
}

export class EsdeCarousel extends EsdePrimary {
  private items = new Map<number, Item & { reflection: HTMLElement }>();
  private surface = document.createElement("div");

  applyTheme(element: ThemeElement) {
    super.applyTheme(element);
    if (!element.has("pos")) this.set("pos", [0, 0.38378]);
    if (!element.has("size")) this.set("size", [1, 0.2324]);
    this.surface.style.cssText = "position:absolute;inset:0;overflow:hidden";
    this.node.appendChild(this.surface);
  }

  get vertical() {
    return this.string("type", "horizontal").startsWith("vertical");
  }

  protected get duration() {
    return this.string("itemTransitions") === "instant" ? 0 : 400;
  }

  move(direction: string) {
    const delta = this.vertical ? { up: -1, down: 1 }[direction] : { left: -1, right: 1 }[direction];
    return !!delta && this.step(delta, true);
  }

  private origin(): readonly [number, number] {
    const align = (value: string, low: string, high: string) => value === low ? 0 : value === high ? 1 : 0.5;
    return [align(this.string("itemHorizontalAlignment"), "left", "right"), align(this.string("itemVerticalAlignment"), "top", "bottom")];
  }

  private visible(spacing: number, itemLength: number, length: number, offset: number) {
    const count = Math.max(1, this.number("maxItemCount", 3));
    let before = 0, after = 2;
    if (offset) {
      const extra = Math.ceil(length * Math.abs(offset) / Math.max(1, Math.min(itemLength, spacing)));
      if (offset < 0) after += extra;
      else before += extra;
    }
    const center = Math.floor(this.camera), inclusion = Math.ceil(count / 2) + 1;
    return [center - inclusion - before, center + inclusion + after];
  }

  private get reflections() {
    return this.bool("reflections", false) && this.string("type", "horizontal") === "horizontal";
  }

  private reflect(item: Item & { reflection: HTMLElement }) {
    const image = item.image.style, style = item.reflection.style;
    style.display = this.reflections && image.display !== "none" ? "" : "none";
    if (style.display === "none") return;
    const falloff = Math.min(10, Math.max(0, this.number("reflectionsFalloff", 1)));
    const mask = falloff > 0 ? `linear-gradient(to top, black, transparent ${100 / falloff}%)` : "none";
    Object.assign(style, { left: image.left, width: image.width, height: image.height, top: `${parseFloat(image.top) + parseFloat(image.height)}px` });
    const mirror = item.reflection.firstElementChild as HTMLElement | null ?? item.reflection.appendChild(document.createElement("div"));
    mirror.style.cssText = image.cssText;
    mirror.style.left = mirror.style.top = "0";
    const texture = mirror.firstElementChild as HTMLElement | null ?? mirror.appendChild(document.createElement("div"));
    texture.style.cssText = (item.image.firstElementChild as HTMLElement).style.cssText;
    style.opacity = String(Math.min(1, Math.max(0.1, this.number("reflectionsOpacity", 0.5))));
    style.setProperty("mask-image", mask);
  }

  private static lerp(focused: number, unfocused: number, distance: number) {
    return unfocused + (focused - unfocused) * Math.max(0, 1 - Math.abs(distance));
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    const color = this.number("color", 0xffffffd8), colorEnd = this.number("colorEnd", color);
    const direction = this.string("gradientType", "horizontal") === "horizontal" ? "to right" : "to bottom";
    this.node.style.background = colorEnd === color ? Color.css(color) : `linear-gradient(${direction}, ${Color.css(color)}, ${Color.css(colorEnd)})`;
    const { w: W, h: H } = this.box, count = this.entries.length;
    const [sizeX, sizeY] = this.pair("itemSize") ?? [0.25, 0.155];
    const iw = sizeX * this.screen.width, ih = sizeY * this.screen.height;
    const maxItems = Math.max(1, this.number("maxItemCount", 3)), scale = this.number("itemScale", 1.2);
    const vertical = this.vertical, origin = this.origin();
    const spacing = vertical ? H / maxItems : W / maxItems;
    const offset = vertical ? this.number("verticalOffset", 0) : this.number("horizontalOffset", 0);
    let xOff = vertical ? (W - iw) * origin[0] : (W - iw) / 2 - this.camera * spacing + W * offset;
    const reflected = this.reflections ? [0, (H - ih * 2) / 2, H - ih - ih * scale][origin[1] * 2] : (H - ih) * origin[1];
    let yOff = vertical ? (H - ih) / 2 - this.camera * spacing + H * offset : reflected;
    if (count === 1) [xOff, yOff] = vertical ? [xOff, (H - ih) / 2] : [(W - iw) / 2 + W * offset, yOff];
    const [first, last] = count === 1 ? [0, 1] : this.visible(spacing, vertical ? ih : iw, vertical ? H : W, offset);
    const margins = this.pair("selectedItemMargins") ?? [0, 0], shift = this.pair("selectedItemOffset") ?? [0, 0];
    const marginUnit = vertical ? this.screen.height : this.screen.width;
    const used = new Set<number>();
    for (let i = first; i < last && count; i++) {
      const entry = this.entries[((i % count) + count) % count];
      const distance = count === 1 ? 0 : i - this.camera, near = Math.max(0, 1 - Math.abs(distance));
      let margin = distance < 0 ? -margins[0] * marginUnit : distance > 0 ? margins[1] * marginUnit : 0;
      if (Math.abs(distance) < 1) margin *= Math.abs(distance);
      const along = count === 1 ? 0 : i * spacing + margin;
      const x = xOff + (vertical ? 0 : along) + shift[0] * this.screen.width * near;
      const y = yOff + (vertical ? along : 0) + shift[1] * this.screen.height * near;
      const itemScale = scale >= 1 ? Math.min(scale, Math.max(1, 1 + (scale - 1) * near)) : Math.max(scale, Math.min(1, 1 + (1 - scale) * (Math.abs(distance) - 1)));
      let item = this.items.get(i);
      if (!item) {
        const created = this.createItem(this.surface), reflection = document.createElement("div");
        reflection.style.cssText = "position:absolute;background-repeat:no-repeat;transform:scaleY(-1)";
        created.node.insertBefore(reflection, created.text);
        this.items.set(i, item = { ...created, reflection });
      }
      used.add(i);
      const style = item.node.style;
      Object.assign(style, { left: `${x}px`, top: `${y}px`, width: `${iw}px`, height: `${ih}px`, zIndex: String(1000 - Math.round(Math.abs(distance) * 10)) });
      style.transformOrigin = `${origin[0] * 100}% ${origin[1] * 100}%`;
      style.transform = itemScale === 1 ? "" : `scale(${itemScale})`;
      style.opacity = String(EsdeCarousel.lerp(1, this.number("unfocusedItemOpacity", 0.5), distance));
      const dimming = EsdeCarousel.lerp(1, this.number("unfocusedItemDimming", 1), distance);
      const saturation = EsdeCarousel.lerp(this.number("imageSaturation", 1), this.number("unfocusedItemSaturation", this.number("imageSaturation", 1)), distance);
      style.filter = dimming === 1 ? "" : `brightness(${dimming})`;
      this.paintItem(item, entry, iw, ih, origin, Math.abs(distance) < 0.5, saturation);
      this.reflect(item);
    }
    for (const [key, item] of this.items) {
      if (used.has(key)) continue;
      item.node.remove();
      this.items.delete(key);
    }
  }
}

export class EsdeGrid extends EsdePrimary {
  private items = new Map<number, Item & { selector: HTMLElement }>();
  private surface = document.createElement("div");

  applyTheme(element: ThemeElement) {
    super.applyTheme(element);
    if (!element.has("pos")) this.set("pos", [0, 0.1]);
    if (!element.has("size")) this.set("size", [1, 0.8]);
    this.surface.style.cssText = "position:absolute;inset:0;overflow:hidden";
    this.node.appendChild(this.surface);
  }

  get vertical() {
    return true;
  }

  protected get duration() {
    return 250;
  }

  private layoutMetrics() {
    const [sx, sy] = this.pair("itemSize") ?? [0.15, 0.25];
    let iw = sx * this.screen.width, ih = sy * this.screen.height;
    if (sx === -1) iw = ih;
    if (sy === -1) ih = iw;
    const scale = this.number("itemScale", 1.05);
    const margin = scale >= 1 && !this.bool("scaleInwards", false) ? [(iw * scale - iw) / 2, (ih * scale - ih) / 2] : [0, 0];
    const spacing = this.pair("itemSpacing");
    const [gx, gy] = spacing ? [spacing[0] * this.screen.width, spacing[1] * this.screen.height] : [(iw * scale - iw) / 2, (ih * scale - ih) / 2];
    const columns = iw + gx > 0 ? Math.max(1, Math.floor((this.box.w - 2 * margin[0] + gx + 0.5) / (iw + gx))) : 1;
    let rows = ih + gy > 0 ? (this.box.h - 2 * margin[1] + gy) / (ih + gy) : 1;
    if (!this.bool("fractionalRows", false)) rows = Math.floor(rows);
    return { iw, ih, gx, gy, margin, columns, rows: Math.max(1, rows), scale };
  }

  move(direction: string) {
    const { columns } = this.layoutMetrics();
    const delta = { left: -1, right: 1, up: -columns, down: columns }[direction];
    if (!delta) return false;
    const next = this.cursor + delta;
    if (next < 0 || next >= this.entries.length) return false;
    return this.step(delta, false);
  }

  page(delta: number) {
    const { columns, rows } = this.layoutMetrics();
    return this.step(delta * columns * Math.max(1, Math.floor(rows)), false);
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    const { iw, ih, gx, gy, margin, columns, rows, scale } = this.layoutMetrics();
    const row = Math.floor(this.cursor / columns);
    const scroll = Math.max(0, row - (Math.floor(rows) - 1));
    const used = new Set<number>();
    const first = Math.max(0, (scroll - 1) * columns), last = Math.min(this.entries.length, (scroll + Math.ceil(rows) + 1) * columns);
    for (let index = first; index < last; index++) {
      const entry = this.entries[index], selected = index === this.cursor;
      const cx = margin[0] + (index % columns) * (iw + gx) + iw / 2;
      const cy = margin[1] + (Math.floor(index / columns) - scroll) * (ih + gy) + ih / 2;
      let item = this.items.get(index);
      if (!item) {
        const created = this.createItem(this.surface), selector = document.createElement("div");
        selector.style.cssText = "position:absolute;inset:0";
        created.node.insertBefore(selector, created.image);
        this.items.set(index, item = { ...created, selector });
      }
      used.add(index);
      const style = item.node.style;
      Object.assign(style, { left: `${cx - iw / 2}px`, top: `${cy - ih / 2}px`, width: `${iw}px`, height: `${ih}px`, zIndex: selected ? "2" : "1" });
      style.transformOrigin = "50% 50%";
      style.transform = selected && scale !== 1 ? `scale(${scale})` : "";
      style.opacity = String(selected ? 1 : this.number("unfocusedItemOpacity", 1));
      const dimming = selected ? 1 : this.number("unfocusedItemDimming", 1);
      style.filter = dimming === 1 ? "" : `brightness(${dimming})`;
      style.backgroundColor = this.state.has("backgroundColor") ? Color.css(this.number("backgroundColor", 0)) : "";
      const selector = item.selector.style, selectorScale = this.number("selectorRelativeScale", 1);
      const path = this.string("selectorImage");
      selector.display = selected && (path || this.state.has("selectorColor")) ? "" : "none";
      if (selected) this.artwork(item.selector, path ? ThemeFiles.url(path) : "", "selector", "100% 100%", "center");
      selector.borderRadius = `${this.number("selectorCornerRadius", 0) * this.screen.width}px`;
      selector.transform = selectorScale === 1 ? "" : `scale(${selectorScale})`;
      selector.zIndex = this.string("selectorLayer", "top") === "top" ? "2" : "0";
      const relative = this.number("imageRelativeScale", 1);
      item.image.style.transform = relative === 1 ? "" : `scale(${relative})`;
      const saturation = this.number("imageSaturation", 1);
      this.paintItem(item, entry, iw, ih, [0.5, 0.5], selected, selected ? saturation : this.number("unfocusedItemSaturation", saturation));
      if (selected && this.state.has("textSelectedColor")) item.text.style.color = Color.css(this.number("textSelectedColor", 0));
    }
    for (const [key, item] of this.items) {
      if (used.has(key)) continue;
      item.node.remove();
      this.items.delete(key);
    }
  }
}

export class EsdeTextList extends EsdePrimary {
  private rows: HTMLElement[] = [];
  private selector = document.createElement("div");
  private texture = this.selector.appendChild(document.createElement("div"));
  private readonly marquee = new Marquee();

  private static luminance(color: number) {
    const channel = (shift: number) => {
      const value = ((color >>> shift) & 255) / 255;
      return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
    };
    return 0.2126 * channel(24) + 0.7152 * channel(16) + 0.0722 * channel(8);
  }

  private static readableColor(color: number, background: number) {
    if (Color.alpha(color) !== 1 || Color.alpha(background) !== 1) return color;
    const base = EsdeTextList.luminance(background) + 0.05;
    const readable = (candidate: number) => {
      const light = EsdeTextList.luminance(candidate) + 0.05;
      return Math.max(light, base) >= 4.5 * Math.min(light, base);
    };
    if (readable(color)) return color;
    const target = base * 4.5 <= 1.05 ? 0xffffffff : 0x000000ff;
    let low = 0, high = 1;
    for (let i = 0; i < 8; i++) {
      const mid = (low + high) / 2;
      if (readable(Color.lerp(color, target, mid))) high = mid;
      else low = mid;
    }
    return Color.lerp(color, target, high);
  }

  applyTheme(element: ThemeElement) {
    super.applyTheme(element);
    if (!element.has("pos")) this.set("pos", [0, 0.1]);
    if (!element.has("size")) this.set("size", [1, 0.8]);
    this.selector.style.cssText = "position:absolute";
    this.texture.style.cssText = "position:absolute;inset:0";
    this.node.appendChild(this.selector);
  }

  get vertical() {
    return true;
  }

  move(direction: string) {
    const delta = { up: -1, down: 1, left: -10, right: 10 }[direction];
    return !!delta && this.step(delta, Math.abs(delta) === 1);
  }

  page(delta: number) {
    return this.step(delta * 10, false);
  }

  stop(restore: boolean) {
    this.marquee.stop();
    super.stop(restore);
  }

  private paintSelector(y: number, font: number) {
    const color = this.number("selectorColor", 0x333333ff), end = this.number("selectorColorEnd", color);
    const image = this.string("selectorImagePath"), tile = this.bool("selectorImageTile", false);
    const fraction = (key: string, min = 0) => Math.max(min, Math.min(1, this.number(key, 0)));
    const height = this.state.has("selectorHeight") ? fraction("selectorHeight") * this.screen.height : font * 1.5;
    const width = this.state.has("selectorWidth") ? fraction("selectorWidth") * this.screen.width : this.box.w;
    const dx = fraction("selectorHorizontalOffset", -1) * (this.parent?.size[0] ?? this.screen.width);
    const dy = fraction("selectorVerticalOffset", -1) * (this.parent?.size[1] ?? this.screen.height);
    Object.assign(this.selector.style, {
      display: this.entries.length ? "" : "none", top: `${y + dy}px`, left: `${dx}px`, width: `${width}px`, height: `${height}px`,
    });
    ImageComponent.paintTexture(this.selector.style, this.texture.style, {
      source: image ? ThemeFiles.url(image) : undefined, color, end, horizontal: this.string("selectorGradientType", "horizontal") === "horizontal",
      fill: tile ? "auto" : "100% 100%", repeat: tile ? "repeat" : "no-repeat", position: "0 0",
    });
    return !image && color === end && width >= this.box.w && height >= font && !dx && !dy ? color : 0;
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    const font = this.number("fontSize", 0.045) * Math.min(this.screen.width, this.screen.height);
    const entry = Math.max(1, font * this.number("lineSpacing", 1.5));
    const count = this.entries.length;
    const visible = Math.min(count, Math.max(1, Math.floor((this.box.h + (entry - font) / 2) / entry)));
    const start = Math.max(0, Math.min(this.cursor - Math.floor(visible / 2), count - visible));
    const margin = this.number("horizontalMargin", 0) * this.screen.width;
    const primary = this.number("primaryColor", 0x0000ffff);
    const selector = this.paintSelector((this.cursor - start) * entry, font);
    const background = this.number("selectedBackgroundColor", 0);
    const align = this.string("horizontalAlignment", "left");
    const family = `"${this.screen.font(this.string("fontPath") || ESDE_FONT)}"`;
    const selected = this.number("selectedColor", primary);
    const selectedColor = this.bool("enhanceContrast", false) ? EsdeTextList.readableColor(selected, Color.alpha(background) ? background : selector) : selected;
    while (this.rows.length < visible) {
      const row = document.createElement("div");
      row.style.cssText = "position:absolute;left:0;right:0;display:flex;align-items:center;white-space:nowrap;overflow:hidden;box-sizing:border-box";
      const label = document.createElement("div");
      label.style.cssText = "flex:1;min-width:0;display:flex;align-items:center;overflow:hidden;white-space:nowrap";
      row.appendChild(label);
      this.node.appendChild(row);
      this.rows.push(row);
    }
    const [left, right] = this.pair("selectedBackgroundMargins") ?? [0, 0];
    const scrolling = count && this.bool("textHorizontalScrolling", true);
    if (!scrolling) this.marquee.stop();
    this.rows.forEach((row, offset) => {
      const index = start + offset, item = this.entries[index], style = row.style, isSelected = index === this.cursor;
      style.display = item && offset < visible ? "flex" : "none";
      if (!item || offset >= visible) return;
      const indicators = this.string("indicators", "symbols");
      const indicator = (item.suspended?.() ? SUSPENDED[indicators] ?? "" : "") + (item.favorite?.() ? INDICATORS[indicators] ?? "" : "");
      const label = indicator + EsdeText.letterCase(item.name, this.string("letterCase")), text = row.firstElementChild as HTMLElement;
      const alignment = { center: "center", right: "flex-end" }[align] ?? "flex-start";
      if (isSelected && scrolling) {
        text.style.justifyContent = alignment;
        this.marquee.show(text, label, this.number("textHorizontalScrollSpeed", 1), this.number("textHorizontalScrollDelay", 3) * 1000, this.number("textHorizontalScrollGap", 1.5));
      } else if (text.textContent !== label) text.textContent = label;
      text.style.justifyContent = isSelected && this.marquee.scrolling ? "flex-start" : alignment;
      Object.assign(style, {
        top: `${offset * entry}px`, height: `${entry}px`, padding: `0 ${margin}px`, fontFamily: family, fontSize: `${font}px`,
        color: Color.css(isSelected ? selectedColor : primary),
      });
      style.backgroundColor = isSelected && background ? Color.css(background) : "";
      style.left = isSelected && background ? `${-left * this.screen.width}px` : "0";
      style.right = isSelected && background ? `${-right * this.screen.width}px` : "0";
      style.borderRadius = isSelected && background ? `${this.number("selectedBackgroundCornerRadius", 0) * this.screen.width}px` : "";
    });
  }
}
