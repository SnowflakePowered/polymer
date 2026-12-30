import { Color } from "@polymer-fe/theme-shell/color";
import type { PropertyValue, Storyboard, ThemeElement } from "../theme/model";
import { elementProperties } from "../theme/properties";
import { StoryboardAnimator, type Animatable } from "./animator";
import type { Binder } from "./binding";
import { ShaderEffects } from "./effects";

export type Rect = readonly [number, number, number, number];

export interface Screen {
  readonly width: number;
  readonly height: number;
  create(name: string, element: ThemeElement): Component;
  font(path: string): string;
  play(path: string): void;
  readonly volume: number;
}

export class Component implements Animatable {
  private static dirty = new Set<Component>();
  private static flushing = false;

  readonly node: HTMLElement;
  parent: Component | null = null;
  readonly children: Component[] = [];
  readonly bindings = new Map<string, string>();
  protected readonly state = new Map<string, PropertyValue>();
  protected box = { x: 0, y: 0, w: 0, h: 0 };
  protected padding: Rect = [0, 0, 0, 0];
  private reflection?: HTMLElement;
  private storyboards = new Map<string, Storyboard>();
  private animator: StoryboardAnimator | null = null;
  protected effects: ShaderEffects | null = null;
  defaultZIndex = 0;
  extra = false;

  constructor(readonly screen: Screen, readonly type: string, readonly name: string) {
    this.node = document.createElement("div");
    this.node.className = `es-${type}`;
    this.node.style.position = "absolute";
    this.node.style.transformOrigin = "0 0";
  }

  static flush() {
    Component.flushing = false;
    const dirty = [...Component.dirty];
    Component.dirty.clear();
    dirty.forEach(component => component.layout());
  }

  /** The axis a stack panel lays its children along, or null when they are positioned. */
  get flow(): "horizontal" | "vertical" | null {
    return null;
  }

  get zIndex() {
    const value = this.state.get("zIndex");
    return typeof value === "number" ? value : this.defaultZIndex;
  }

  get size(): readonly [number, number] {
    return [this.box.w, this.box.h];
  }

  propertyType(name: string) {
    return elementProperties[this.type]?.[name] ?? elementProperties.control[name];
  }

  applyTheme(element: ThemeElement) {
    this.extra = element.extra > 0;
    element.properties.forEach((value, key) => this.set(key, value));
    element.bindings.forEach((value, key) => this.bindings.set(key, value));
    this.storyboards = element.storyboards;
    const shaders = element.children.filter(([, child]) => child.type === "shader").map(([, child]) => child);
    this.effects = shaders.length ? new ShaderEffects(shaders) : null;
    for (const [key, child] of element.children) {
      if (key === "itemTemplate" || child.type === "shader") continue;
      const component = this.screen.create(key, child);
      if (!["pos", "x", "y"].some(name => child.has(name))) component.set("pos", [0, 0]);
      if (!["size", "minSize", "maxSize", "w", "h"].some(name => child.has(name))) component.set("size", [1, 1]);
      this.add(component);
    }
    this.select("");
  }

  add(child: Component) {
    child.parent = this;
    this.children.push(child);
    this.node.appendChild(child.node);
    this.invalidate();
  }

  clear() {
    for (const child of this.children) {
      child.stop(false);
      child.node.remove();
    }
    this.children.length = 0;
  }

  get(name: string): PropertyValue | undefined {
    return this.state.get(name);
  }

  set(name: string, value: PropertyValue) {
    const previous = this.state.get(name);
    if (previous === value || (Array.isArray(previous) && Array.isArray(value) && previous.every((item, index) => item === value[index]))) return;
    this.state.set(name, value);
    this.changed(name, value);
    this.invalidate();
  }

  protected changed(_name: string, _value: PropertyValue) {}

  invalidate() {
    Component.dirty.add(this);
    if (Component.flushing) return;
    Component.flushing = true;
    queueMicrotask(Component.flush);
  }

  number(name: string, fallback: number) {
    const value = this.state.get(name);
    return typeof value === "number" ? value : fallback;
  }

  pair(name: string): readonly [number, number] | undefined {
    const value = this.state.get(name);
    return Array.isArray(value) ? [value[0], value[1]] : undefined;
  }

  string(name: string, fallback = "") {
    const value = this.state.get(name);
    return typeof value === "string" ? value : fallback;
  }

  bool(name: string, fallback: boolean) {
    const value = this.state.get(name);
    return typeof value === "boolean" ? value : fallback;
  }

  bind(binder: Binder) {
    for (const [property, expression] of this.bindings) {
      const type = this.propertyType(property) ?? "STRING";
      this.set(property, binder.value(expression, type === "PATH" ? "STRING" : type, this.bindingDefaults, property));
    }
    if (this.effects) {
      this.effects.bind(binder);
      this.invalidate();
    }
    for (const storyboard of this.storyboards.values()) {
      for (const animation of storyboard.animations) {
        if (animation.enabledExpression) animation.enabled = binder.value(animation.enabledExpression, "BOOLEAN") === true;
      }
    }
    this.children.forEach(child => child.bind(binder));
  }

  /** Whether a GLSL shader draws this component, in place of the CSS approximations of its shaders. */
  protected get glslDrawn() {
    return false;
  }

  protected get bindingDefaults() {
    return false;
  }

  hasStoryboard(event: string, property?: string): boolean {
    const storyboard = this.storyboards.get(event);
    if (storyboard && (!property || storyboard.animations.some(animation => animation.property === property))) return true;
    return this.children.some(child => child.hasStoryboard(event, property));
  }

  protected deselect() {
    this.children.forEach(child => child.deselect());
    this.animator?.stop(true);
    this.animator = null;
  }

  select(event: string): boolean {
    let selected = false;
    for (const child of this.children) selected = child.select(event) || selected;
    if (this.animator?.storyboard.event === event) return true;
    const storyboard = this.storyboards.get(event);
    if (!storyboard) return selected;
    this.animator?.stop(false);
    this.animator = new StoryboardAnimator(this, storyboard);
    this.animator.start();
    return true;
  }

  suspend(active: boolean) {
    this.children.forEach(child => child.suspend(active));
  }

  stop(restore: boolean) {
    Component.dirty.delete(this);
    this.children.forEach(child => child.stop(restore));
    this.animator?.stop(restore);
    this.animator = null;
  }

  parentRect(): Rect {
    return this.parent ? this.parent.clientRect() : [0, 0, this.screen.width, this.screen.height];
  }

  clientRect(): Rect {
    const [left, top, right, bottom] = this.padding;
    return [left, top, Math.max(0, this.box.w - left - right), Math.max(0, this.box.h - top - bottom)];
  }

  protected measure(width: number | undefined, height: number | undefined, _parent: Rect): [number | undefined, number | undefined] {
    return [width, height];
  }

  protected geometry() {
    const [cx, cy, cw, ch] = this.parentRect();
    const pos = this.pair("pos") ?? [0, 0];
    let x = cx + pos[0] * cw, y = cy + pos[1] * ch;
    if (this.state.has("x")) x = cx + this.number("x", 0) * cw;
    if (this.state.has("y")) y = cy + this.number("y", 0) * ch;
    const size = this.pair("size");
    let w = size ? size[0] * cw : undefined, h = size ? size[1] * ch : undefined;
    if (this.state.has("w")) w = this.number("w", 0) * cw;
    if (this.state.has("h")) h = this.number("h", 0) * ch;
    if (this.bool("fitImage", false)) {
      const image = this.parent?.children.find(child => child.type === "image");
      if (image?.size[0]) {
        w = image.size[0];
        h = image.size[1];
        x = cx + (cw - w) / 2;
        y = cy + (ch - h) / 2;
      }
    }
    const offset = this.pair("offset");
    if (offset) {
      x += offset[0] * this.screen.width;
      y += offset[1] * this.screen.height;
    }
    x += this.number("offsetX", 0) * this.screen.width;
    y += this.number("offsetY", 0) * this.screen.height;
    const flow = this.parent?.flow;
    if (flow) {
      [x, y] = [0, 0];
      const sized = !this.state.has("maxSize");
      if (flow === "horizontal") [w, h] = [this.type === "text" ? undefined : w, sized ? ch : h];
      else [w, h] = [sized ? cw : w, this.type === "text" ? undefined : h];
    }
    return { x, y, w, h, cw, ch };
  }

  layout() {
    const { x, y, w, h, cw, ch } = this.geometry();
    const [mw, mh] = this.measure(w, h, this.parentRect());
    this.box = { x, y, w: mw ?? 0, h: mh ?? 0 };
    const padding = this.state.get("padding");
    if (Array.isArray(padding)) {
      const normalized = padding.every(value => Math.abs(value) < 1);
      this.padding = normalized ? [padding[0] * cw, padding[1] * ch, padding[2] * cw, padding[3] * ch] : [padding[0], padding[1], padding[2], padding[3]];
    }
    this.paint(mw === undefined, mh === undefined);
    const ordered = [...this.children].sort((a, b) => a.zIndex - b.zIndex);
    this.arrange(ordered);
    ordered.forEach(child => child.layout());
  }

  protected arrange(ordered: Component[]) {
    if (ordered.some((child, index) => this.node.children[index] !== child.node)) ordered.forEach(child => this.node.appendChild(child.node));
  }

  protected paintReflection(source: HTMLElement, height: number, text = "") {
    const [top, bottom] = this.pair("reflexion") ?? [0, 0];
    if (!top && !bottom) {
      this.reflection?.remove();
      this.reflection = undefined;
      return;
    }
    const mirror = this.reflection ??= document.createElement("div");
    if (mirror.parentNode !== this.node) this.node.appendChild(mirror);
    const mask = `linear-gradient(to top, rgba(0,0,0,${top}), rgba(0,0,0,${bottom}))`;
    mirror.style.cssText = `position:absolute;left:0;top:${height}px;width:100%;height:100%;pointer-events:none;transform:scaleY(-1);mask-image:${mask}`;
    if (source === this.node) {
      const label = document.createElement("div");
      label.style.cssText = source.style.cssText;
      Object.assign(label.style, { left: "0", top: "0", transform: "none", opacity: "1" });
      label.textContent = text;
      mirror.replaceChildren(label);
    } else mirror.replaceChildren(source.cloneNode(true));
  }

  fontSize() {
    const pixels = this.number("fontSize", 0.035) * Math.min(this.screen.width, this.screen.height);
    return Math.max(1, Math.floor(pixels));
  }

  protected glow(style: CSSStyleDeclaration) {
    const [x, y] = this.pair("glowOffset") ?? [0, 0];
    const radius = this.number("glowSize", 2);
    style.textShadow = radius && this.state.has("glowColor") ? `${x}px ${y}px ${radius}px ${Color.css(this.number("glowColor", 0))}` : "";
  }

  protected transform() {
    const origin = this.parent?.flow ? [0, 0] : this.pair("origin") ?? [0, 0];
    const parts = [`translate(${-origin[0] * 100}%, ${-origin[1] * 100}%)`];
    const rotation = this.number("rotation", 0);
    if (rotation) {
      const [rx, ry] = this.pair("rotationOrigin") ?? [0.5, 0.5];
      parts.push(`translate(${rx * 100}%, ${ry * 100}%)`, `rotate(${rotation}deg)`, `translate(${-rx * 100}%, ${-ry * 100}%)`);
    }
    const scale = this.number("scale", 1);
    if (scale !== 1) {
      const [sx, sy] = this.pair("scaleOrigin") ?? [0.5, 0.5];
      parts.push(`translate(${sx * 100}%, ${sy * 100}%)`, `scale(${scale})`, `translate(${-sx * 100}%, ${-sy * 100}%)`);
    }
    return parts.join(" ");
  }

  private flowStyle() {
    const style = this.node.style, parent = this.parent, flow = parent?.flow;
    style.position = flow ? "relative" : "absolute";
    style.order = flow ? String(parent!.children.indexOf(this)) : "";
    style.flexShrink = flow ? "0" : "";
    const cross = (this.pair("origin") ?? [0, 0])[flow === "horizontal" ? 1 : 0];
    style.alignSelf = !flow ? "" : cross >= 1 ? "flex-end" : cross > 0 ? "center" : "flex-start";
  }

  private clipRect() {
    const rect = this.state.get("clipRect");
    if (!Array.isArray(rect) || rect.length < 4) return "";
    let [left, top] = [0, 0];
    for (let node: Component | null = this; node; node = node.parent) [left, top] = [left + node.box.x, top + node.box.y];
    const origin = this.pair("origin") ?? [0, 0];
    [left, top] = [left - origin[0] * this.box.w, top - origin[1] * this.box.h];
    const [x, y, w, h] = [rect[0] * this.screen.width, rect[1] * this.screen.height, rect[2] * this.screen.width, rect[3] * this.screen.height];
    return `inset(${y - top}px ${left + this.box.w - x - w}px ${top + this.box.h - y - h}px ${x - left}px)`;
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    const style = this.node.style;
    style.left = `${this.box.x}px`;
    style.top = `${this.box.y}px`;
    style.width = autoWidth ? "" : `${this.box.w}px`;
    style.height = autoHeight ? "" : `${this.box.h}px`;
    style.transform = this.transform();
    style.opacity = String(Math.max(0, Math.min(1, this.number("opacity", 1))));
    style.display = this.bool("visible", true) ? "" : "none";
    style.overflow = this.bool("clipChildren", false) ? "hidden" : "";
    this.flowStyle();
    style.clipPath = this.clipRect();
    if (!this.effects) return;
    const { filter, boxShadow, borderRadius } = this.glslDrawn ? { filter: "", boxShadow: "", borderRadius: "" } : this.effects.css(this.box.h);
    style.filter = filter;
    style.boxShadow = boxShadow;
    style.borderRadius = borderRadius;
    if (borderRadius) style.overflow = "hidden";
  }
}
