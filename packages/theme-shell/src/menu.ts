import type { ChromeStyle } from "@polymer-fe/frontend";
import type { NavigationRouter, InputAction } from "@polymer-fe/frontend/navigation";
import { TextEntry, type KeyboardLayout, type KeyDefinition } from "@polymer-fe/frontend/text-input";
import { Color } from "./color";

export type MenuCue = "navigate" | "select" | "back" | "increase" | "decrease" | "enable" | "disable"
  | "menu" | "pause" | "resume" | "suspend" | "quit" | "key" | "delete" | "submit";

export interface ShellScreen {
  readonly width: number;
  readonly height: number;
  font(url: string): string;
  play(url: string): void;
  feedback?(cue: MenuCue): void;
  volume: number;
}

export type MenuChoice = Readonly<{ value: string; label: string }>;
export type MenuEntry =
  | Readonly<{ kind: "action"; label: string; run: () => void }>
  | Readonly<{ kind: "choice"; label: string; choices: readonly MenuChoice[]; value: string; change: (value: string) => void }>
  | Readonly<{ kind: "slider"; label: string; value: number; min: number; max: number; step: number; format: (value: number) => string; change: (value: number) => void }>
  | Readonly<{ kind: "submenu"; label: string; platform?: string; icon?: string | null; open: () => MenuPage }>;
export type MenuPage = Readonly<{ title: string; icon?: string | null; text?: string; detail?: boolean; initial?: number; horizontal?: boolean; entries: readonly MenuEntry[]; closed?: () => void }>;

export type MenuFrame = {
  page: MenuPage; visible: number;
  activate(index: number): void; hover(index: number): void;
  drag(index: number, pointer: PointerEvent, track: HTMLElement, paint: (value: number) => void): void;
  entries: readonly MenuEntry[]; cursor: number; first: number;
  previous?: readonly MenuEntry[];
  push(page: MenuPage): void; back(): void; step(delta: number): void; adjust(index: number, delta: number): void; choose(index: number, value: string): void;
};

export type MenuView = { update(frame: MenuFrame): void; dispose(): void };

export type MenuText = { font: string; size: number; color: number };
export type MenuLook = Partial<Readonly<{
  background: number;
  corner: readonly [number, number];
  title: Partial<MenuText>;
  text: Partial<MenuText>;
  footer: Partial<MenuText>;
  selected: number;
  selector: number;
  selectorEnd: number;
  separator: number;
  arrow: string;
  option: string;
  knob: string;
}>>;

const FONT = "theme:///resources/ubuntu_condensed.ttf";

/** The look of Batocera's menus. Colors are 0xRRGGBBAA, fonts and icons are URLs and sizes are in pixels. */
export class MenuStyle {
  visibleRows?(page: MenuPage): number;
  previewRows = 0;
  hover = true;
  mount?(host: HTMLElement, frame: MenuFrame): MenuView;
  select?(entry: MenuEntry, focus: () => void, commit: () => void): void;
  openChoice?(index: number): boolean;
  shortcut?(page: MenuPage, action: InputAction): boolean;
  background = 0xffffffff;
  corner: readonly [number, number] = [16, 16];
  title: MenuText;
  text: MenuText;
  footer: MenuText;
  selected = 0xffffffff;
  selector = 0x878787ff;
  selectorEnd = 0x878787ff;
  separator = 0xc6c7c6ff;
  arrow = "theme:///resources/arrow.svg";
  option = "theme:///resources/option_arrow.svg";
  knob = "theme:///resources/slider_knob.svg";

  constructor(private screen: ShellScreen, look: MenuLook = {}) {
    const size = (fraction: number) => fraction * Math.min(screen.width, screen.height);
    const { title, text, footer, ...rest } = look;
    this.title = MenuStyle.merge({ font: FONT, size: size(0.085), color: 0x555555ff }, title);
    this.text = MenuStyle.merge({ font: FONT, size: size(0.045), color: 0x777777ff }, text);
    this.footer = MenuStyle.merge({ font: FONT, size: size(0.035), color: 0xc6c6c6ff }, footer);
    MenuStyle.merge<MenuStyle>(this, rest);
  }

  private static merge<T extends object>(target: T, values: Partial<T> = {}) {
    for (const [key, value] of Object.entries(values)) if (value !== undefined) (target as Record<string, unknown>)[key] = value;
    return target;
  }

  font(style: MenuText) {
    return `font-family:"${this.screen.font(style.font)}";font-size:${style.size}px;color:${Color.css(style.color)}`;
  }

  mask(element: HTMLElement, path: string, color: number) {
    element.style.backgroundColor = Color.css(color);
    element.style.setProperty("mask-image", `url("${path}")`);
    element.style.setProperty("mask-size", "contain");
    element.style.setProperty("mask-repeat", "no-repeat");
    element.style.setProperty("mask-position", "center");
  }

  /** The same look for the host's own prompts, such as the theme picker. */
  chrome(): ChromeStyle {
    const surface = Color.hex(this.background), divider = Color.hex(this.separator);
    const selector = Color.hex(this.selector), selected = Color.hex(this.selected), text = Color.hex(this.text.color);
    const button = { fill: "#00000000", text, stroke: divider, focusFill: selector, focusText: selected };
    return {
      scrim: "#00000080", surface, border: "#00000000", borderWidth: 0, divider, shadow: "#00000000",
      rounding: this.corner[0] / 2, padding: this.text.size, width: Math.min(this.screen.height * 1.125, this.screen.width * 0.9),
      title: { font: this.title.font, size: this.title.size, color: Color.hex(this.title.color), uppercase: true },
      body: { font: this.text.font, size: this.text.size, color: text },
      align: "center", accent: selector, selection: selector, selectionText: selected,
      button, primary: button, focusRing: "#00000000", buttonRounding: 4,
    };
  }

  /** A panel centered on the screen with the theme's frame drawn as a stretched background. */
  panel(width: number) {
    const panel = document.createElement("div");
    panel.style.cssText = `position:absolute;left:50%;top:50%;transform:translate(-50%,-50%);width:${width}px;max-height:${this.screen.height * 0.9}px;display:flex;flex-direction:column;overflow:hidden;border-radius:${this.corner[0] / 2}px;background-color:${Color.css(this.background)}`;
    return panel;
  }
}

/** Overlay that takes input through the navigation router until it is closed. */
export abstract class Overlay {
  readonly node = document.createElement("div");
  private unregister: () => void;

  constructor(protected screen: ShellScreen, protected style: MenuStyle, router: NavigationRouter, host: HTMLElement, protected closed: () => void, navigation = false) {
    this.node.style.cssText = "position:absolute;inset:0;background:rgba(0,0,0,0.5)";
    host.appendChild(this.node);
    this.unregister = router.register({ root: this.node, overlay: true, navigation, handle: action => this.handle(action) });
  }

  protected abstract handle(action: InputAction): boolean;

  close() {
    this.unregister();
    this.node.remove();
    this.closed();
  }
}

type SliderEntry = Extract<MenuEntry, { kind: "slider" }>;

export class MenuOverlay extends Overlay {
  private stack: { page: MenuPage; cursor: number; first?: number; pinned?: boolean }[];
  private last?: MenuFrame;
  private view?: MenuView;
  private drag: { id: number; entry: SliderEntry; left: number; width: number; value: number; paint(value: number): void } | null = null;

  constructor(screen: ShellScreen, style: MenuStyle, router: NavigationRouter, host: HTMLElement, page: MenuPage, closed: () => void = () => {}) {
    super(screen, style, router, host, closed);
    this.stack = [{ page, cursor: page.initial ?? 0 }];
    this.node.addEventListener("click", event => {
      if (event.target === this.node) this.back(false);
    });
    this.node.addEventListener("wheel", event => this.pointed(() => this.step(Math.sign((event as WheelEvent).deltaY))));
    this.node.addEventListener("pointermove", event => this.slide(event as PointerEvent));
    this.node.addEventListener("pointerup", event => {
      if (this.drag?.id !== (event as PointerEvent).pointerId) return;
      this.slide(event as PointerEvent);
      const { entry, value } = this.drag;
      this.drag = null;
      this.pointed(() => this.adjust(entry, value));
    });
    this.node.addEventListener("pointercancel", event => {
      if (this.drag?.id !== (event as PointerEvent).pointerId) return;
      this.drag = null;
      this.render();
    });
    this.render();
  }

  private get top() {
    return this.stack[this.stack.length - 1];
  }

  refresh(style = this.style) {
    if (style !== this.style) {
      this.view?.dispose();
      this.view = undefined;
    }
    this.style = style;
    this.render();
  }

  close() {
    this.view?.dispose();
    this.view = undefined;
    for (const { page } of this.stack.splice(0).reverse()) page.closed?.();
    super.close();
  }

  replace(page: MenuPage) {
    this.top.page = page;
    this.top.cursor = page.initial ?? Math.min(this.top.cursor, page.entries.length - 1);
    this.render();
  }

  back(close = false) {
    this.screen.feedback?.("back");
    this.stack.pop()?.page.closed?.();
    if (this.stack.length && !close) this.render();
    else this.close();
  }

  private step(delta: number) {
    const count = this.top.page.entries.length;
    this.top.pinned = false;
    if (count > 1 && delta) {
      this.top.cursor = (this.top.cursor + delta + count) % count;
      this.screen.feedback?.("navigate");
    }
  }

  private pointed(change: () => void) {
    if (!this.stack.length) return;
    const before = this.last;
    change();
    if (this.stack.length && before === this.last) this.render();
  }

  private select(index: number, entry: MenuEntry, apply: () => void) {
    const top = this.top;
    const focus = () => {
      if (top.cursor === index) return;
      top.cursor = index;
      top.pinned = true;
      this.screen.feedback?.("navigate");
      this.render();
    };
    const commit = () => {
      if (this.top !== top || !this.node.isConnected) return;
      this.pointed(() => {
        top.cursor = index;
        apply();
      });
    };
    if (this.style.select) this.style.select(entry, focus, commit);
    else commit();
  }

  private slide(pointer: PointerEvent) {
    const drag = this.drag;
    if (!drag || pointer.pointerId !== drag.id) return;
    const { min, max, step } = drag.entry;
    const fraction = Math.max(0, Math.min(1, (pointer.clientX - drag.left) / drag.width));
    const value = min + Math.round(fraction * (max - min) / step) * step;
    drag.value = Math.min(max, Number(value.toFixed(8)));
    drag.paint(drag.value);
  }

  private adjust(entry: SliderEntry, value: number) {
    const next = Math.max(entry.min, Math.min(entry.max, Number(value.toFixed(8))));
    if (next === entry.value) return;
    this.screen.feedback?.(next > entry.value ? "increase" : "decrease");
    entry.change(next);
  }

  protected handle(action: InputAction) {
    const { page } = this.top;
    if (this.style.shortcut?.(page, action)) return true;
    const entry = page.entries[this.top.cursor];
    const before = this.last;
    if (action.type === "back" || action.type === "pause" || action.type === "confirm") {
      this.back(action.type !== "back");
      return true;
    }
    if (action.type === "move" && page.horizontal && (action.direction === "left" || action.direction === "right")) this.step(action.direction === "left" ? -1 : 1);
    else if (action.type === "move" && (action.direction === "up" || action.direction === "down")) this.step(action.direction === "up" ? -1 : 1);
    else if (action.type === "move" && entry?.kind === "choice") {
      this.select(this.top.cursor, entry, () => this.cycle(entry, action.direction === "left" ? -1 : 1));
      return true;
    }
    else if (action.type === "move" && entry?.kind === "slider") {
      const next = entry.value + (action.direction === "left" ? -entry.step : entry.step);
      this.adjust(entry, next);
    }
    else if (action.type === "activate" && entry) {
      this.select(this.top.cursor, entry, () => this.activate(entry));
      return true;
    }
    else return true;
    if (this.stack.length && before === this.last) this.render();
    return true;
  }

  private cycle(entry: Extract<MenuEntry, { kind: "choice" }>, delta: number) {
    const index = entry.choices.findIndex(choice => choice.value === entry.value);
    const next = entry.choices[(index + delta + entry.choices.length) % entry.choices.length];
    if (!next) return;
    if (next.value !== entry.value) {
      const enabled = next.value === "true" || next.value === "on";
      const disabled = next.value === "false" || next.value === "off";
      this.screen.feedback?.(enabled ? "enable" : disabled ? "disable" : "select");
    }
    entry.change(next.value);
  }

  push(page: MenuPage) {
    this.stack.push({ page, cursor: page.initial ?? 0 });
    this.render();
  }

  private activate(entry: MenuEntry) {
    if (entry.kind === "action" || entry.kind === "submenu") this.screen.feedback?.("select");
    if (entry.kind === "action") entry.run();
    else if (entry.kind === "submenu") {
      const page = entry.open();
      this.stack.push({ page, cursor: page.initial ?? 0 });
    }
    else if (entry.kind === "choice" && !this.style.openChoice?.(this.top.cursor)) this.cycle(entry, 1);
  }

  private hover(index: number) {
    if (!this.drag && this.top.cursor !== index) this.pointed(() => Object.assign(this.top, { cursor: index, pinned: true }));
  }

  private click(index: number, entry: MenuEntry) {
    this.select(index, entry, () => {
      if (entry.kind === "choice" && this.style.openChoice) this.top.pinned = true;
      if (entry.kind !== "slider") this.activate(entry);
    });
  }

  private startDrag(index: number, entry: MenuEntry, pointer: PointerEvent, track: HTMLElement, paint: (value: number) => void) {
    const bounds = track.getBoundingClientRect();
    if (this.drag || !bounds.width || entry.kind !== "slider") return;
    this.top.cursor = index;
    this.top.pinned = true;
    this.drag = { id: pointer.pointerId, entry, left: bounds.left, width: bounds.width, value: entry.value, paint };
    (pointer.currentTarget as HTMLElement).setPointerCapture(pointer.pointerId);
    this.slide(pointer);
  }

  private row(entry: MenuEntry, index: number, selected: boolean, height: number) {
    const { style } = this;
    const row = document.createElement("div");
    if (style.hover) row.addEventListener("pointerenter", event => {
      if (event.pointerType !== "touch") this.hover(index);
    });
    row.addEventListener("click", () => this.click(index, entry));
    const color = selected ? style.selected : style.text.color;
    const background = selected ? `linear-gradient(to right, ${Color.css(style.selector)}, ${Color.css(style.selectorEnd)})` : "transparent";
    row.style.cssText = `display:flex;align-items:center;flex:none;height:${height}px;padding:0 ${height * 0.4}px;border-bottom:1px solid ${Color.css(style.separator)};background:${background};${style.font(style.text)};color:${Color.css(color)}`;
    const label = document.createElement("span");
    label.style.cssText = "flex:1;white-space:nowrap;overflow:hidden;text-overflow:ellipsis";
    label.textContent = entry.label.toUpperCase();
    row.appendChild(label);
    if (entry.kind === "choice") {
      const value = document.createElement("span");
      value.style.cssText = `display:flex;align-items:center;gap:${height * 0.15}px`;
      const current = entry.choices.find(choice => choice.value === entry.value)?.label ?? entry.value;
      const [left, right] = [document.createElement("span"), document.createElement("span")];
      for (const [arrow, flip] of [[left, true], [right, false]] as const) {
        arrow.style.cssText = `display:inline-block;width:${style.text.size * 0.6}px;height:${style.text.size * 0.6}px;${flip ? "transform:scale(-1,1)" : ""}`;
        style.mask(arrow, style.option, color);
        arrow.addEventListener("click", event => {
          event.stopPropagation();
          this.pointed(() => {
            this.top.cursor = index;
            this.cycle(entry, flip ? -1 : 1);
          });
        });
      }
      const text = document.createElement("span");
      text.textContent = current.toUpperCase();
      value.append(left, text, right);
      row.appendChild(value);
    } else if (entry.kind === "slider") {
      const value = document.createElement("span");
      value.style.cssText = `display:flex;align-items:center;gap:${height * 0.25}px`;
      const track = document.createElement("span");
      const width = height * 4;
      track.style.cssText = `position:relative;display:inline-block;width:${width}px;height:${Math.max(2, height * 0.06)}px;background:${Color.css(color)}`;
      const knob = document.createElement("span");
      const size = style.text.size * 0.8;
      knob.style.cssText = `position:absolute;top:50%;left:var(--progress);width:${size}px;height:${size}px;transform:translate(-50%,-50%)`;
      style.mask(knob, style.knob, color);
      track.appendChild(knob);
      value.style.cursor = "pointer";

      const text = document.createElement("span");
      text.style.cssText = `min-width:${style.text.size * 2.5}px;text-align:right`;
      const paint = (current: number) => {
        const fraction = (current - entry.min) / (entry.max - entry.min || 1);
        track.style.setProperty("--progress", fraction * 100 + "%");
        text.textContent = entry.format(current);
      };
      paint(entry.value);
      value.addEventListener("pointerdown", event => this.startDrag(index, entry, event, track, paint));
      value.append(track, text);
      row.appendChild(value);
    } else if (entry.kind === "submenu") {
      const arrow = document.createElement("span");
      arrow.style.cssText = `display:inline-block;width:${style.text.size * 0.6}px;height:${style.text.size * 0.6}px`;
      style.mask(arrow, style.arrow, color);
      row.appendChild(arrow);
    }
    return row;
  }

  private render() {
    if (this.drag) return;
    const { page } = this.top;
    const entries = page.entries;
    const cursor = this.top.cursor = Math.max(0, Math.min(this.top.cursor, entries.length - 1));
    const { style, screen } = this;
    const rowHeight = style.text.size * 2;
    const visible = style.visibleRows?.(page) ?? Math.max(1, Math.floor((screen.height * 0.9 - style.title.size * 1.6) / rowHeight) - 1);
    const centered = cursor - Math.floor(visible / 2), pinned = this.top.pinned && this.top.first !== undefined ? Math.max(cursor - visible + 1, Math.min(cursor, this.top.first)) : centered;
    const first = this.top.first = Math.max(0, Math.min(pinned, entries.length - visible));
    const frame: MenuFrame = {
      page, entries, cursor, first, visible,
      activate: index => this.click(index, entries[index]),
      hover: index => { if (style.hover) this.hover(index); },
      drag: (index, pointer, track, paint) => this.startDrag(index, entries[index], pointer, track, paint),
      previous: this.last?.page === page ? this.last.entries : undefined,
      push: page => this.push(page),
      back: () => this.back(false),
      step: delta => this.pointed(() => this.step(delta)),
      adjust: (index, delta) => this.pointed(() => {
        const entry = entries[index];
        if (entry.kind !== "slider") return;
        this.top.cursor = index;
        this.top.pinned = true;
        this.adjust(entry, entry.value + entry.step * delta);
      }),
      choose: (index, value) => this.select(index, entries[index], () => {
        const entry = entries[index];
        if (entry.kind !== "choice") return;
        const position = (key: string) => entry.choices.findIndex(choice => choice.value === key);
        this.cycle(entry, position(value) - position(entry.value));
      }),
    };
    this.last = frame;
    if (style.mount) {
      if (this.view && frame.previous) this.view.update(frame);
      else {
        this.view?.dispose();
        this.view = style.mount(this.node, frame);
      }
      return;
    }
    const width = Math.min(screen.height * 1.125, screen.width * 0.9);
    const panel = style.panel(width);
    const title = document.createElement("div");
    title.style.cssText = `flex:none;text-align:center;padding:${style.title.size * 0.25}px 0;${style.font(style.title)}`;
    title.textContent = page.title.toUpperCase();
    panel.appendChild(title);
    if (page.text) {
      const text = document.createElement("div");
      text.style.cssText = `flex:none;padding:0 ${style.text.size}px ${style.text.size * 0.5}px;white-space:pre-wrap;text-align:center;${style.font(style.text)}`;
      text.textContent = page.text;
      panel.appendChild(text);
    }
    const list = document.createElement("div");
    list.style.cssText = `display:flex;flex-direction:column;border-top:1px solid ${Color.css(style.separator)}`;
    entries.slice(first, first + visible + style.previewRows).forEach((entry, index) => list.appendChild(this.row(entry, first + index, first + index === cursor, rowHeight)));
    panel.appendChild(list);
    this.node.replaceChildren(panel);
  }
}

export class CaptureOverlay extends MenuOverlay {
  protected handle() {
    return true;
  }
}

const characters = (text: string): KeyDefinition[] => text.split("").map(char => ({ char }));
const LAYOUT: KeyboardLayout = {
  letters: [
    [...characters("1234567890"), { command: "backspace", label: "DEL" }],
    characters("qwertyuiop"), characters("asdfghjkl'"), characters("zxcvbnm,.-"),
    [{ command: "shift", label: "SHIFT" }, { command: "symbols", label: "SYM" }, { command: "space", label: "SPACE", span: 4 },
      { command: "left", label: "<" }, { command: "right", label: ">" }, { command: "submit", label: "OK" }, { command: "cancel", label: "CANCEL" }],
  ],
  symbols: [
    characters("!@#$%^&*()"), characters("_+={}[]|\\:"), characters(";\"<>?/~`"),
    [{ command: "symbols", label: "ABC" }, { command: "space", label: "SPACE", span: 4 }, { command: "backspace", label: "DEL" },
      { command: "submit", label: "OK" }, { command: "cancel", label: "CANCEL" }],
  ],
};

/** Batocera's on-screen keyboard: a grid of keys under the text being typed. */
export class KeyboardOverlay extends Overlay {
  private entry = new TextEntry();
  private row = 0;
  private column = 0;
  private stopListening: () => void;

  constructor(screen: ShellScreen, style: MenuStyle, router: NavigationRouter, host: HTMLElement, private title: string, text: string, private maxLength: number | null, private systemKeyboard: boolean, private finish: (result: "submit" | "cancel", text: string) => void) {
    super(screen, style, router, host, () => {}, systemKeyboard);
    this.entry.reset(text, maxLength);
    this.stopListening = this.entry.listen(window, result => this.done(result));
    this.render();
    if (systemKeyboard) queueMicrotask(() => this.node.querySelector("input")?.focus());
  }

  private get rows() {
    return this.entry.rows(LAYOUT);
  }

  private done(result: "submit" | "cancel") {
    this.screen.feedback?.(result === "submit" ? "submit" : "back");
    this.stopListening();
    this.close();
    this.finish(result, this.entry.text);
  }

  protected handle(action: InputAction) {
    if (this.systemKeyboard) {
      if (action.type === "back") this.done("cancel");
      else if (action.type === "pause" || action.type === "confirm") this.done("submit");
      else return false;
      return true;
    }
    const rows = this.rows;
    if (action.type === "back") {
      this.screen.feedback?.("delete");
      this.entry.press({ command: "backspace" });
    } else if (action.type === "pause" || action.type === "confirm") return this.done("submit"), true;
    else if (action.type === "move") {
      this.screen.feedback?.("navigate");
      const vertical = action.direction === "up" ? -1 : action.direction === "down" ? 1 : 0;
      this.row = (this.row + vertical + rows.length) % rows.length;
      const width = rows[this.row].length;
      this.column = vertical ? Math.min(this.column, width - 1) : (this.column + (action.direction === "left" ? -1 : 1) + width) % width;
    } else if (action.type === "activate" && this.press()) return true;
    this.settle();
    return true;
  }

  private press() {
    const key = this.rows[this.row][this.column];
    const result = this.entry.press(key);
    if (result) this.done(result);
    else this.screen.feedback?.("command" in key && key.command === "backspace" ? "delete" : "key");
    return !!result;
  }

  private settle() {
    this.row = Math.min(this.row, this.rows.length - 1);
    this.column = Math.min(this.column, this.rows[this.row].length - 1);
    this.render();
  }

  private systemField(panel: HTMLElement) {
    const field = document.createElement("input");
    field.setAttribute("data-system-keyboard", "");
    field.setAttribute("aria-label", this.title || "Text");
    field.value = this.entry.text;
    if (this.maxLength !== null) field.maxLength = this.maxLength;
    field.style.cssText = `margin:0.5em 0;padding:0.3em;${this.style.font(this.style.text)}`;
    field.addEventListener("input", () => this.entry.reset(field.value, this.maxLength));
    this.entry.addEventListener("change", () => { if (field.value !== this.entry.text) field.value = this.entry.text; });
    panel.appendChild(field);
    for (const result of ["submit", "cancel"] as const) {
      const button = document.createElement("button");
      button.textContent = result === "submit" ? "OK" : "Cancel";
      button.style.cssText = `padding:0.3em;${this.style.font(this.style.text)}`;
      button.addEventListener("click", () => this.done(result));
      panel.appendChild(button);
    }
  }

  private render() {
    const { style, screen } = this;
    const width = Math.min(screen.height * 1.4, screen.width * 0.95);
    const panel = style.panel(width);
    panel.style.padding = `${style.text.size * 0.5}px`;
    const title = document.createElement("div");
    title.style.cssText = `text-align:center;${style.font(style.title)}`;
    title.textContent = this.title.toUpperCase();
    if (this.systemKeyboard) {
      panel.appendChild(title);
      this.systemField(panel);
      this.node.replaceChildren(panel);
      return;
    }
    const field = document.createElement("div");
    field.style.cssText = `margin:${style.text.size * 0.4}px 0;padding:${style.text.size * 0.3}px;border:2px solid ${Color.css(style.selector)};white-space:pre;${style.font(style.text)}`;
    field.textContent = `${this.entry.text.slice(0, this.entry.caret)}|${this.entry.text.slice(this.entry.caret)}`;
    panel.append(title, field);
    this.rows.forEach((keys, row) => {
      const line = document.createElement("div");
      line.style.cssText = `display:flex;gap:${style.text.size * 0.15}px;margin-top:${style.text.size * 0.15}px`;
      keys.forEach((key, column) => {
        const selected = row === this.row && column === this.column;
        const cell = document.createElement("div");
        cell.style.cssText = `flex:${key.span ?? 1};text-align:center;padding:${style.text.size * 0.25}px 0;border-radius:4px;background:${Color.css(selected ? style.selector : 0x00000018)};${style.font(style.text)};color:${Color.css(selected ? style.selected : style.text.color)}`;
        cell.textContent = this.entry.label(key);
        cell.addEventListener("click", () => {
          Object.assign(this, { row, column });
          if (!this.press()) this.settle();
        });
        line.appendChild(cell);
      });
      panel.appendChild(line);
    });
    this.node.textContent = "";
    this.node.appendChild(panel);
  }
}
