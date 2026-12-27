import { Color } from "../engine/color";
import { QObject } from "../engine/object";
import { KEYS, type KeyEvent } from "../input/keys";
import { Item } from "./item";

const WEIGHTS: readonly [number, number][] = [[0, 100], [12, 200], [25, 300], [50, 400], [57, 500], [63, 600], [75, 700], [81, 800], [87, 900]];
const CAPITALIZATION = ["none", "uppercase", "lowercase", "none", "capitalize"];
const MARKUP: Readonly<Record<string, readonly [string, string]>> = { b: ["font-weight", "bold"], strong: ["font-weight", "bold"], i: ["font-style", "italic"], em: ["font-style", "italic"], u: ["text-decoration", "underline"], s: ["text-decoration", "line-through"] };

/** The `font` group of a text item. */
export class Font extends QObject {
  static override readonly properties: typeof QObject.properties = {
    family: { type: "string" }, pixelSize: { type: "real", value: 16 }, pointSize: { type: "real", value: -1 }, weight: { type: "int", value: 50 },
    bold: { type: "bool" }, italic: { type: "bool" }, capitalization: { type: "int" }, hintingPreference: { type: "int" }, letterSpacing: { type: "real" }, underline: { type: "bool" },
    strikeout: { type: "bool" }, wordSpacing: { type: "real" }, styleName: { type: "string" },
  };
  static override readonly enums: typeof QObject.enums = { MixedCase: 0, AllUppercase: 1, AllLowercase: 2, SmallCaps: 3, Capitalize: 4, Thin: 0, ExtraLight: 12, Light: 25, Normal: 50, Medium: 57, DemiBold: 63, Bold: 75, ExtraBold: 81, Black: 87, PreferDefaultHinting: 0, PreferNoHinting: 1, PreferVerticalHinting: 2, PreferFullHinting: 3 };

  constructor(private owner: Text) {
    super();
  }

  override changed(name: string) {
    super.changed(name);
    this.owner.textChanged();
  }

  get size() {
    const points = this.property("pointSize")!.peek() as number;
    return points > 0 ? points * 4 / 3 : this.property("pixelSize")!.peek() as number;
  }

  get cssWeight() {
    if (this.property("bold")!.peek()) return 700;
    const weight = this.property("weight")!.peek() as number;
    return weight > 100 ? weight : WEIGHTS.reduce((best, entry) => Math.abs(entry[0] - weight) < Math.abs(best[0] - weight) ? entry : best)[1];
  }

  apply(style: CSSStyleDeclaration, size: number) {
    const family = this.property("family")!.peek() as string;
    style.setProperty("font-family", family ? `"${family}"` : "");
    style.setProperty("font-size", `${size}px`);
    style.setProperty("font-weight", String(this.cssWeight));
    style.setProperty("font-style", this.property("italic")!.peek() ? "italic" : "normal");
    style.setProperty("text-transform", CAPITALIZATION[this.property("capitalization")!.peek() as number] ?? "none");
    style.setProperty("letter-spacing", `${this.property("letterSpacing")!.peek()}px`);
    style.setProperty("word-spacing", `${this.property("wordSpacing")!.peek()}px`);
    style.setProperty("font-variant-caps", this.property("capitalization")!.peek() === 3 ? "small-caps" : "normal");
    style.setProperty("text-decoration", [this.property("underline")!.peek() && "underline", this.property("strikeout")!.peek() && "line-through"].filter(Boolean).join(" ") || "none");
  }
}
QObject.install(Font);

/** QtQuick `Text`. Its implicit size comes from a hidden copy laid out by the shell and read back a frame later. */
export class Text extends Item {
  static override readonly properties: typeof QObject.properties = {
    text: { type: "string" }, color: { type: "color" }, horizontalAlignment: { type: "int", value: 1 }, verticalAlignment: { type: "int", value: 0x20 },
    wrapMode: { type: "int" }, elide: { type: "int", value: 3 }, lineHeight: { type: "real", value: 1 }, lineHeightMode: { type: "int" },
    maximumLineCount: { type: "int", value: 0 }, textFormat: { type: "int", value: 2 }, style: { type: "int" }, styleColor: { type: "color" },
    padding: { type: "real" }, leftPadding: { type: "real" }, rightPadding: { type: "real" }, topPadding: { type: "real" }, bottomPadding: { type: "real" },
    contentWidth: { type: "real" }, contentHeight: { type: "real" }, paintedWidth: { type: "real" }, paintedHeight: { type: "real" },
    lineCount: { type: "int", value: 1 }, truncated: { type: "bool" }, fontSizeMode: { type: "int" }, minimumPixelSize: { type: "real", value: 12 }, renderType: { type: "int" },
    linkColor: { type: "color", value: "#0000ff" }, hoveredLink: { type: "string" },
  };
  static override readonly signals: typeof QObject.signals = { linkActivated: ["link"], linkHovered: ["link"] };
  static override readonly methods: typeof QObject.methods = ["font"];
  static override readonly enums: typeof QObject.enums = {
    AlignLeft: 1, AlignRight: 2, AlignHCenter: 4, AlignJustify: 8, AlignTop: 0x20, AlignBottom: 0x40, AlignVCenter: 0x80,
    NoWrap: 0, WordWrap: 1, WrapAnywhere: 3, Wrap: 4, WrapAtWordBoundaryOrAnywhere: 4, ElideLeft: 0, ElideRight: 1, ElideMiddle: 2, ElideNone: 3,
    AutoText: 2, PlainText: 0, RichText: 1, StyledText: 4, MarkdownText: 3, Normal: 0, Outline: 1, Raised: 2, Sunken: 3,
    QtRendering: 0, NativeRendering: 1, ProportionalHeight: 0, FixedHeight: 1, FixedSize: 0, HorizontalFit: 1, VerticalFit: 2, Fit: 3,
  };
  private static host: HTMLElement | null = null;
  private static pending = new Set<Text>();
  private static live = new Set<Text>();
  private static frame = 0;
  private fontGroup: Font | null = null;
  private readonly inner = document.createElement("div");
  private readonly content = this.inner.appendChild(document.createElement("span"));
  private measurer: HTMLElement | null = null;
  private natural: HTMLElement | null = null;
  private fit: { low: number; high: number; size: number } | null = null;
  private elisionFrame = 0;
  private elided: string | null = null;
  private shown = "";

  constructor() {
    super();
    Text.live.add(this);
    this.inner.style.cssText = "position:absolute;left:0;top:0;right:0;bottom:0;display:flex;flex-direction:column;box-sizing:border-box";
    this.node.appendChild(this.inner);
    for (const side of ["left", "right", "top", "bottom"]) this.property(`${side}Padding`)!.bind(() => this.property("padding")!.get(), "padding");
  }

  get font() {
    return this.fontGroup ??= new Font(this);
  }

  private static readonly MEASURED = new Set(["text", "wrapMode", "elide", "elideWidth", "lineHeight", "lineHeightMode", "padding", "leftPadding", "rightPadding", "topPadding", "bottomPadding", "textFormat", "maximumLineCount", "fontSizeMode", "minimumPixelSize"]);

  override changed(name: string) {
    super.changed(name);
    if (Text.MEASURED.has(name) || (name === "width" || name === "height") && this.explicit(name)) this.textChanged();
  }

  textChanged() {
    cancelAnimationFrame(this.elisionFrame);
    this.elided = null;
    this.fit = null;
    if (this.read<number>("fontSizeMode") & 2 && this.explicit("height") && !this.read<number>("lineHeightMode")) {
      const [, , top, bottom] = this.paddings();
      const available = Math.max(0, this.read<number>("height") - top - bottom);
      const high = Math.floor(available / (1.36 * this.read<number>("lineHeight")));
      const low = Math.min(this.font.size, Math.max(1, this.read<number>("minimumPixelSize")));
      if (high < this.font.size) this.fit = { low, high: Math.max(low, high), size: Math.max(low, high) };
    }
    this.repaint();
    if (!this.read<number>("implicitHeight")) this.property("implicitHeight")!.store(this.lineHeightPx);
    if (!this.read<number>("implicitWidth") && !this.wraps) this.property("implicitWidth")!.store(this.plain.length * this.font.size * 0.55);
    Text.pending.add(this);
    if (!Text.frame) Text.frame = requestAnimationFrame(() => Text.measureAll());
  }

  private get rich() {
    return this.read<number>("textFormat") !== 0 && /<[a-z/][^>]*>/i.test(this.read<string>("text"));
  }

  private static decode(text: string) {
    return text.replace(/&nbsp;/g, " ").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, "\"").replace(/&amp;/g, "&");
  }

  private get plain() {
    const text = this.read<string>("text");
    if (/^NaN\s*%$/.test(text)) return "—";
    return this.rich ? Text.decode(text.replace(/<br\s*\/?>/gi, "\n").replace(/<[^>]+>/g, "")) : text;
  }

  private markup(target: HTMLElement) {
    const stack = [target];
    for (const part of this.read<string>("text").split(/(<[^>]+>)/)) {
      const tag = /^<(\/)?([a-z][a-z0-9]*)([^>]*)>$/i.exec(part), top = stack[stack.length - 1];
      if (!tag) {
        if (part) top.appendChild(document.createTextNode(Text.decode(part)));
        continue;
      }
      const [, closing, name, attributes] = tag, lower = name.toLowerCase();
      if (lower === "br") top.appendChild(document.createTextNode("\n"));
      else if (closing) stack.length = Math.max(1, stack.length - 1);
      else if (!attributes.trim().endsWith("/")) {
        const span = top.appendChild(document.createElement("span")), color = /color\s*=\s*["']?([^"' >]+)/i.exec(attributes);
        if (MARKUP[lower]) span.style.setProperty(...MARKUP[lower]);
        if (lower === "font" && color) span.style.setProperty("color", color[1]);
        if (lower === "a") this.link(span, /href\s*=\s*["']?([^"' >]+)/i.exec(attributes)?.[1] ?? "");
        stack.push(span);
      }
    }
  }

  private link(span: HTMLElement, href: string) {
    span.style.setProperty("color", Color.css(this.read("linkColor")));
    span.style.setProperty("text-decoration", "underline");
    span.style.setProperty("pointer-events", "auto");
    span.addEventListener("click", () => this.signal("linkActivated")!.emit(href));
    for (const [type, value] of [["pointerenter", href], ["pointerleave", ""]]) span.addEventListener(type, () => {
      this.property("hoveredLink")!.set(value);
      this.signal("linkHovered")!.emit(value);
    });
  }

  private get wraps() {
    return this.read<number>("wrapMode") !== 0;
  }

  private get explicitWidth() {
    return this.explicit("width");
  }

  private paddings() {
    return ["left", "right", "top", "bottom"].map(side => this.read<number>(`${side}Padding`));
  }

  private get lineHeightPx() {
    const height = this.read<number>("lineHeight");
    return this.read<number>("lineHeightMode") === 1 ? height : (this.fit?.size ?? this.font.size) * 1.36 * height;
  }

  private get layoutScale() {
    if (!this.attachments.has("Layout") || this.wraps || this.read("fontSizeMode") || this.read<number>("elide") !== 3) return 1;
    if (Number(this.font.property("pointSize")!.peek()) <= 0) return 1;
    const [left, right, top, bottom] = this.paddings();
    const width = Math.max(0, this.width - left - right), height = Math.max(0, this.height - top - bottom);
    return Math.min(1, height / (this.lineHeightPx || 1), width / Math.max(1, this.implicitWidth - left - right));
  }

  private typeset(style: CSSStyleDeclaration, scale = 1) {
    this.font.apply(style, (this.fit?.size ?? this.font.size) * scale);
    style.setProperty("line-height", `${this.lineHeightPx * scale}px`);
    style.setProperty("white-space", this.wraps && this.explicitWidth ? "pre-wrap" : "pre");
    style.setProperty("overflow-wrap", this.read<number>("wrapMode") >= 3 ? "anywhere" : "normal");
  }

  protected override paint() {
    super.paint();
    const style = this.inner.style, [left, right, top, bottom] = this.paddings(), elide = this.read<number>("elide") !== 3;
    this.typeset(style, this.layoutScale);
    style.setProperty("color", Color.css(this.read("color")));
    const outline = Color.css(this.read("styleColor")), shadows = { 1: [[-1, -1], [1, -1], [-1, 1], [1, 1]], 2: [[0, 1]], 3: [[0, -1]] }[this.read<number>("style")];
    style.setProperty("text-shadow", shadows ? shadows.map(([x, y]) => `${x}px ${y}px 0 ${outline}`).join(", ") : "none");
    style.setProperty("padding", `${top}px ${right}px ${bottom}px ${left}px`);
    style.setProperty("text-align", { 2: "right", 4: "center", 8: "justify" }[this.read<number>("horizontalAlignment") & 0xf] ?? "left");
    style.setProperty("justify-content", { 0x40: "flex-end", 0x80: "center" }[this.read<number>("verticalAlignment") & 0xf0] ?? "flex-start");
    style.setProperty("overflow", elide || this.wraps ? "hidden" : "visible");
    const limit = this.read<number>("maximumLineCount");
    this.content.style.setProperty("flex", "none");
    this.content.style.setProperty("max-height", limit > 0 ? `${limit * this.lineHeightPx}px` : "none");
    this.content.style.setProperty("overflow", limit > 0 || elide ? "hidden" : "visible");
    this.content.style.setProperty("text-overflow", elide && !this.wraps ? "ellipsis" : "clip");
    const shown = `${this.rich}:${this.read("linkColor")}:${this.elided ?? this.read<string>("text")}`;
    if (this.shown === shown) return;
    this.shown = shown;
    this.content.textContent = this.rich ? "" : this.elided ?? this.plain;
    if (this.rich) this.markup(this.content);
  }

  private measure() {
    if (this.destroyed) return;
    const node = this.measurer ??= document.createElement("div");
    if (!node.parentElement) Text.measuringHost().appendChild(node);
    this.typeset(node.style);
    node.style.setProperty("position", "absolute");
    const constrained = this.wraps && this.explicitWidth;
    node.style.setProperty("max-width", constrained ? `${Math.max(0, this.read<number>("width") - this.paddings()[0] - this.paddings()[1])}px` : "none");
    node.textContent = "";
    const label = constrained ? node.appendChild(document.createElement("span")) : node;
    if (this.rich) this.markup(label);
    else label.textContent = this.plain || " ";
    if (constrained || this.fit) {
      const natural = this.natural ??= Text.measuringHost().appendChild(document.createElement("div"));
      this.font.apply(natural.style, this.font.size);
      natural.style.setProperty("position", "absolute");
      natural.style.setProperty("white-space", "pre");
      natural.textContent = this.rich ? "" : this.plain;
      if (this.rich) this.markup(natural);
    } else {
      this.natural?.remove();
      this.natural = null;
    }
  }

  private fitSize(tooWide: boolean, tooTall: boolean) {
    const mode = this.read<number>("fontSizeMode");
    if (!mode) return false;
    const overflow = !!(mode & 1) && tooWide || !!(mode & 2) && tooTall;
    if (!this.fit && !overflow) return false;
    const size = this.font.size, minimum = Math.min(size, Math.max(1, this.read<number>("minimumPixelSize")));
    const fit = this.fit ??= { low: minimum, high: size, size };
    if (overflow) fit.high = fit.size;
    else fit.low = fit.size;
    const next = fit.high - fit.low <= 1 ? fit.low : Math.max(fit.low, Math.floor((fit.low + fit.high) / 2));
    if (!Number.isFinite(next) || next === fit.size) return false;
    fit.size = next;
    Text.pending.add(this);
    this.repaint();
    return true;
  }

  private elideLines(node: HTMLElement, width: number, height: number) {
    const characters = Array.from(this.plain);
    const mode = this.read<number>("elide");
    let low = -1, high = characters.length, measured = 0;
    const label = (length: number) => {
      if (length < 0) return "";
      const prefix = mode === 0 ? 0 : mode === 2 ? Math.ceil(length / 2) : length;
      const suffix = characters.length - length + prefix;
      return characters.slice(0, prefix).join("").trimEnd() + "…" + characters.slice(suffix).join("").trimStart();
    };
    const probe = () => {
      const middle = Math.floor((low + high) / 2);
      node.textContent = label(middle);
      this.elisionFrame = requestAnimationFrame(() => {
        const bounds = node.getBoundingClientRect();
        if (bounds.height > height + 0.5 || Math.max(bounds.width, node.scrollWidth) > width) high = middle;
        else {
          low = middle;
          measured = Math.ceil(bounds.width);
        }
        if (high - low > 1) return probe();
        this.elided = label(low);
        if (this instanceof TextMetrics) this.property("elidedText")!.store(this.elided);
        else for (const name of ["contentWidth", "paintedWidth"]) this.property(name)!.store(measured);
        this.repaint();
      });
    };
    probe();
  }

  private visibleLines(node: HTMLElement, lines: number, overflow: boolean, available: number) {
    const mode = this.read<number>("elide");
    if (this instanceof TextMetrics) {
      const width = this.read<number>("elideWidth");
      if (mode !== 3 && width > 0 && node.getBoundingClientRect().width > width) this.elideLines(node, width, Infinity);
      else this.property("elidedText")!.store(this.plain);
      return lines;
    }
    if (!this.explicitWidth || mode === 3 || this.rich || this.wraps && mode !== 1) return lines;
    const height = this.lineHeightPx || 1;
    const visible = this.wraps ? Math.min(lines, Math.max(1, Math.floor((available + 0.5) / height))) : lines;
    const [left, right] = this.paddings();
    if (overflow || visible < lines) this.elideLines(node, this.width - left - right, visible * height);
    return visible;
  }

  private collect() {
    if (this.destroyed || !this.measurer || Text.pending.has(this)) return;
    const [left, right, top, bottom] = this.paddings(), empty = !this.plain;
    const bounds = this.measurer.getBoundingClientRect();
    const wrapped = this.wraps && this.explicitWidth ? this.measurer.firstElementChild?.getBoundingClientRect() : null;
    const width = empty ? 0 : Math.ceil(wrapped?.width || bounds.width);
    const natural = this.natural?.getBoundingClientRect();
    const limit = this.read<number>("maximumLineCount"), lines = Math.max(1, Math.round(bounds.height / (this.lineHeightPx || 1)));
    const clipped = limit > 0 && lines > limit;
    const tooWide = this.explicitWidth && Math.max(bounds.width, this.measurer.scrollWidth) > this.width - left - right + 0.5;
    const tooTall = this.explicit("height") && bounds.height > this.height - top - bottom + 0.5;
    if (this.fitSize(tooWide, tooTall || clipped)) return;
    const visible = this.visibleLines(this.measurer, clipped ? limit : lines, clipped || tooWide, tooTall ? this.height - top - bottom : Infinity);
    const height = Math.ceil(visible < lines ? visible * this.lineHeightPx : bounds.height);
    this.property("lineCount")!.store(visible);
    this.property("truncated")!.store(clipped || this.read<number>("elide") !== 3 && (tooWide || tooTall));
    for (const name of ["contentWidth", "paintedWidth"]) this.property(name)!.store(width);
    for (const name of ["contentHeight", "paintedHeight"]) this.property(name)!.store(height);
    this.property("implicitWidth")!.store(Math.ceil(natural?.width ?? width) + left + right);
    this.property("implicitHeight")!.store(height + top + bottom);
  }

  private static measuringHost() {
    if (Text.host?.parentElement) return Text.host;
    Text.host = document.createElement("div");
    Text.host.style.cssText = "position:absolute;left:0;top:0;width:100000px;height:0;overflow:hidden;visibility:hidden";
    document.body.appendChild(Text.host);
    return Text.host;
  }

  private static measureAll() {
    const texts = [...Text.pending];
    Text.pending.clear();
    for (const text of texts) text.measure();
    requestAnimationFrame(() => {
      for (const text of texts) text.collect();
      Text.frame = Text.pending.size ? requestAnimationFrame(() => Text.measureAll()) : 0;
    });
  }

  static refresh() {
    for (const text of Text.live) text.textChanged();
  }

  override destroy() {
    cancelAnimationFrame(this.elisionFrame);
    this.measurer?.remove();
    this.natural?.remove();
    Text.pending.delete(this);
    Text.live.delete(this);
    super.destroy();
  }
}
QObject.install(Text);

/** QtQuick `TextMetrics`: an invisible `Text` whose measured size gives `width`, `height` and `advanceWidth`. */
export class TextMetrics extends Text {
  static override readonly properties: typeof QObject.properties = { elideWidth: { type: "real" }, advanceWidth: { type: "real" }, boundingRect: { type: "var" }, tightBoundingRect: { type: "var" }, elidedText: { type: "string" } };

  constructor() {
    super();
    this.property("visible")!.store(false);
    this.property("advanceWidth")!.bind(() => this.property("contentWidth")!.get(), "advanceWidth");
    for (const name of ["boundingRect", "tightBoundingRect"]) this.property(name)!.bind(() => ({ x: 0, y: 0, width: this.property("width")!.get(), height: this.property("height")!.get() }), name);
  }
}
QObject.install(TextMetrics);

export class IntValidator extends QObject {
  static override readonly properties: typeof QObject.properties = {
    bottom: { type: "int", value: -2147483648 }, top: { type: "int", value: 2147483647 },
  };

  accepts(text: string) {
    const value = Number(text);
    return /^[+-]?\d+$/.test(text) && value >= (this.property("bottom")!.get() as number) && value <= (this.property("top")!.get() as number);
  }
}
QObject.install(IntValidator);

/** QtQuick `TextInput`: a single line of text edited by typed keys while it has focus. */
export class TextInput extends Text {
  static override readonly properties: typeof QObject.properties = {
    cursorPosition: { type: "int" }, cursorVisible: { type: "bool" }, readOnly: { type: "bool" }, maximumLength: { type: "int", value: 32767 },
    echoMode: { type: "int" }, selectByMouse: { type: "bool" }, selectionColor: { type: "color" }, selectedTextColor: { type: "color" },
    inputMethodHints: { type: "int" }, displayText: { type: "string" }, acceptableInput: { type: "bool", value: true }, validator: { type: "var", value: null }, textFormat: { type: "int" },
  };
  static override readonly signals: typeof QObject.signals = { accepted: [], editingFinished: [], textEdited: [] };
  static override readonly methods: typeof QObject.methods = ["selectAll", "clear", "insert", "remove"];

  constructor() {
    super();
    this.property("acceptableInput")!.bind(() => {
      const validator = this.property("validator")!.get();
      return !(validator instanceof IntValidator) || validator.accepts(this.property("text")!.get() as string);
    }, "acceptableInput");
  }

  override keyPressed(event: KeyEvent) {
    if (this.read<boolean>("readOnly")) return;
    const text = this.read<string>("text");
    if (event.key === KEYS.Backspace) this.edit(text.slice(0, -1));
    else if (event.key === KEYS.Return || event.key === KEYS.Enter) {
      if (this.read<boolean>("acceptableInput")) this.signal("accepted")!.emit();
    } else if (event.text && event.text >= " " && text.length < this.read<number>("maximumLength")) this.edit(text + event.text);
    else return;
    event.accepted = true;
  }

  private edit(text: string) {
    this.property("text")!.set(text);
    this.property("cursorPosition")!.store(text.length);
    this.signal("textEdited")!.emit();
  }

  selectAll() {}

  clear() {
    this.edit("");
  }

  insert(position: number, text: string) {
    const current = this.read<string>("text");
    this.edit(current.slice(0, position) + text + current.slice(position));
  }

  remove(start: number, end: number) {
    const current = this.read<string>("text");
    this.edit(current.slice(0, start) + current.slice(end));
  }
}
QObject.install(TextInput);

/** QtQuick `TextEdit`: an editable, multi-line `TextInput` that renders markup by default. */
export class TextEdit extends TextInput {
  static override readonly properties: typeof QObject.properties = {
    textFormat: { type: "int", value: 2 }, textMargin: { type: "real" }, tabStopDistance: { type: "real", value: 80 }, selectByKeyboard: { type: "bool" },
    persistentSelection: { type: "bool" }, textDocument: { type: "var", value: null },
  };
}
QObject.install(TextEdit);
