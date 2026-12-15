import type { ChromeStyle } from "@polymer-fe/frontend";
import type { NavigationRouter, InputAction } from "@polymer-fe/frontend/navigation";
import { TextEntry, type KeyboardLayout, type KeyDefinition } from "@polymer-fe/frontend/text-input";
import { Color } from "../theme/color";
import { ThemeFiles } from "../theme/files";
import type { ThemeElement } from "../theme/model";
import type { Theme } from "../theme/theme";
import type { Screen } from "./component";

export type MenuChoice = Readonly<{ value: string; label: string }>;
export type MenuEntry =
  | Readonly<{ kind: "action"; label: string; run: () => void }>
  | Readonly<{ kind: "choice"; label: string; choices: readonly MenuChoice[]; value: string; change: (value: string) => void }>
  | Readonly<{ kind: "slider"; label: string; value: number; min: number; max: number; step: number; format: (value: number) => string; change: (value: number) => void }>
  | Readonly<{ kind: "submenu"; label: string; open: () => MenuPage }>;
export type MenuPage = Readonly<{ title: string; text?: string; entries: readonly MenuEntry[]; closed?: () => void }>;

type TextStyle = { font: string; size: number; color: number };

const FONT = "theme:///resources/ubuntu_condensed.ttf";

/** The look of Batocera's menus, read from a theme's `menu` view with EmulationStation's defaults. */
export class MenuStyle {
  background = 0xffffffff;
  frame = "theme:///resources/frame.png";
  corner: readonly [number, number] = [16, 16];
  title: TextStyle;
  text: TextStyle;
  footer: TextStyle;
  selected = 0xffffffff;
  selector = 0x878787ff;
  selectorEnd = 0x878787ff;
  separator = 0xc6c7c6ff;
  arrow = "theme:///resources/arrow.svg";
  option = "theme:///resources/option_arrow.svg";
  editor = "theme:///resources/textinput_ninepatch.png";
  knob = "theme:///resources/slider_knob.svg";

  constructor(private screen: Screen, theme?: Theme) {
    const size = (fraction: number) => fraction * Math.min(screen.width, screen.height);
    this.title = { font: FONT, size: size(0.085), color: 0x555555ff };
    this.text = { font: FONT, size: size(0.045), color: 0x777777ff };
    this.footer = { font: FONT, size: size(0.035), color: 0xc6c6c6ff };
    const menu = theme?.view("menu");
    if (!menu) return;
    this.applyBackground(menu.element("menubg"));
    this.applyText(this.title, menu.element("menutitle"));
    this.applyText(this.footer, menu.element("menufooter"));
    const text = menu.element("menutext");
    this.applyText(this.text, text);
    if (text) {
      this.selected = text.number("selectedColor", this.selected);
      this.selector = this.selectorEnd = text.number("selectorColor", this.selector);
      this.selectorEnd = text.number("selectorColorEnd", this.selectorEnd);
      this.separator = text.number("separatorColor", this.separator);
    }
    const icons = menu.element("menuicons");
    this.arrow = icons?.string("arrow") || this.arrow;
    this.option = icons?.string("option_arrow") || this.option;
    this.editor = menu.element("menutextedit")?.string("inactive") || this.editor;
    this.knob = menu.element("menuslider")?.string("path") || this.knob;
  }

  private applyBackground(element: ThemeElement | undefined) {
    if (!element) return;
    this.background = element.number("color", element.number("centerColor", this.background));
    this.frame = element.string("path") || this.frame;
    this.corner = element.pair("cornerSize") ?? this.corner;
  }

  private applyText(style: TextStyle, element: ThemeElement | undefined) {
    if (!element) return;
    style.font = element.string("fontPath") || style.font;
    style.size = element.has("fontSize") ? element.number("fontSize", 0) * Math.min(this.screen.width, this.screen.height) : style.size;
    style.color = element.number("color", style.color);
  }

  font(style: TextStyle) {
    return `font-family:"${this.screen.font(style.font)}";font-size:${style.size}px;color:${Color.css(style.color)}`;
  }

  mask(element: HTMLElement, path: string, color: number) {
    element.style.backgroundColor = Color.css(color);
    element.style.setProperty("mask-image", `url("${ThemeFiles.url(path)}")`);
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
      title: { font: ThemeFiles.url(this.title.font), size: this.title.size, color: Color.hex(this.title.color), uppercase: true },
      body: { font: ThemeFiles.url(this.text.font), size: this.text.size, color: text },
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

  constructor(protected screen: Screen, protected style: MenuStyle, router: NavigationRouter, host: HTMLElement, protected closed: () => void) {
    this.node.style.cssText = "position:absolute;inset:0;background:rgba(0,0,0,0.5)";
    host.appendChild(this.node);
    this.unregister = router.register({ root: this.node, overlay: true, handle: action => this.handle(action) });
  }

  protected abstract handle(action: InputAction): boolean;

  close() {
    this.unregister();
    this.node.remove();
    this.closed();
  }
}

export class MenuOverlay extends Overlay {
  private stack: { page: MenuPage; cursor: number }[];

  constructor(screen: Screen, style: MenuStyle, router: NavigationRouter, host: HTMLElement, page: MenuPage, closed: () => void = () => {}) {
    super(screen, style, router, host, closed);
    this.stack = [{ page, cursor: 0 }];
    this.render();
  }

  private get top() {
    return this.stack[this.stack.length - 1];
  }

  refresh() {
    this.render();
  }

  close() {
    for (const { page } of this.stack.splice(0).reverse()) page.closed?.();
    super.close();
  }

  replace(page: MenuPage) {
    this.top.page = page;
    this.top.cursor = Math.min(this.top.cursor, page.entries.length - 1);
    this.render();
  }

  protected handle(action: InputAction) {
    const { page } = this.top;
    const entry = page.entries[this.top.cursor];
    if (action.type === "back" || action.type === "pause") {
      this.stack.pop()?.page.closed?.();
      if (this.stack.length && action.type === "back") this.render();
      else this.close();
      return true;
    }
    if (action.type === "move" && (action.direction === "up" || action.direction === "down")) {
      const count = page.entries.length;
      if (count) this.top.cursor = (this.top.cursor + (action.direction === "up" ? -1 : 1) + count) % count;
    } else if (action.type === "move" && entry?.kind === "choice") this.cycle(entry, action.direction === "left" ? -1 : 1);
    else if (action.type === "move" && entry?.kind === "slider") {
      const next = entry.value + (action.direction === "left" ? -entry.step : entry.step);
      entry.change(Math.max(entry.min, Math.min(entry.max, next)));
    }
    else if (action.type === "activate" && entry) this.activate(entry);
    else return true;
    this.render();
    return true;
  }

  private cycle(entry: Extract<MenuEntry, { kind: "choice" }>, delta: number) {
    const index = entry.choices.findIndex(choice => choice.value === entry.value);
    const next = entry.choices[(index + delta + entry.choices.length) % entry.choices.length];
    if (next) entry.change(next.value);
  }

  private activate(entry: MenuEntry) {
    if (entry.kind === "action") entry.run();
    else if (entry.kind === "submenu") this.stack.push({ page: entry.open(), cursor: 0 });
    else if (entry.kind === "choice") this.cycle(entry, 1);
  }

  private row(entry: MenuEntry, selected: boolean, height: number) {
    const { style } = this;
    const row = document.createElement("div");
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
      const fraction = (entry.value - entry.min) / Math.max(1, entry.max - entry.min);
      knob.style.cssText = `position:absolute;top:50%;left:${fraction * width}px;width:${size}px;height:${size}px;transform:translate(-50%,-50%)`;
      style.mask(knob, style.knob, color);
      track.appendChild(knob);
      const text = document.createElement("span");
      text.style.cssText = `min-width:${style.text.size * 2.5}px;text-align:right`;
      text.textContent = entry.format(entry.value);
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
    const { page } = this.top;
    const cursor = this.top.cursor = Math.max(0, Math.min(this.top.cursor, page.entries.length - 1));
    const { style, screen } = this;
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
    const rowHeight = style.text.size * 2;
    const visible = Math.max(1, Math.floor((screen.height * 0.9 - style.title.size * 1.6) / rowHeight) - 1);
    const first = Math.max(0, Math.min(cursor - Math.floor(visible / 2), page.entries.length - visible));
    const list = document.createElement("div");
    list.style.cssText = `display:flex;flex-direction:column;border-top:1px solid ${Color.css(style.separator)}`;
    page.entries.slice(first, first + visible).forEach((entry, index) => list.appendChild(this.row(entry, first + index === cursor, rowHeight)));
    panel.appendChild(list);
    this.node.textContent = "";
    this.node.appendChild(panel);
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

  constructor(screen: Screen, style: MenuStyle, router: NavigationRouter, host: HTMLElement, private title: string, text: string, maxLength: number | null, private finish: (result: "submit" | "cancel", text: string) => void) {
    super(screen, style, router, host, () => {});
    this.entry.reset(text, maxLength);
    this.stopListening = this.entry.listen(window, result => this.done(result));
    this.render();
  }

  private get rows() {
    return this.entry.rows(LAYOUT);
  }

  private done(result: "submit" | "cancel") {
    this.stopListening();
    this.close();
    this.finish(result, this.entry.text);
  }

  protected handle(action: InputAction) {
    const rows = this.rows;
    if (action.type === "back") this.entry.press({ command: "backspace" });
    else if (action.type === "pause") return this.done("submit"), true;
    else if (action.type === "move") {
      const vertical = action.direction === "up" ? -1 : action.direction === "down" ? 1 : 0;
      this.row = (this.row + vertical + rows.length) % rows.length;
      const width = rows[this.row].length;
      this.column = vertical ? Math.min(this.column, width - 1) : (this.column + (action.direction === "left" ? -1 : 1) + width) % width;
    } else if (action.type === "activate") {
      const result = this.entry.press(rows[this.row][this.column]);
      if (result) return this.done(result), true;
    }
    this.row = Math.min(this.row, this.rows.length - 1);
    this.column = Math.min(this.column, this.rows[this.row].length - 1);
    this.render();
    return true;
  }

  private render() {
    const { style, screen } = this;
    const width = Math.min(screen.height * 1.4, screen.width * 0.95);
    const panel = style.panel(width);
    panel.style.padding = `${style.text.size * 0.5}px`;
    const title = document.createElement("div");
    title.style.cssText = `text-align:center;${style.font(style.title)}`;
    title.textContent = this.title.toUpperCase();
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
        line.appendChild(cell);
      });
      panel.appendChild(line);
    });
    this.node.textContent = "";
    this.node.appendChild(panel);
  }
}
