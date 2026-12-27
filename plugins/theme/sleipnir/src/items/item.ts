import { Cell } from "../engine/reactive";
import { QObject } from "../engine/object";
import { Anchors, type AnchorLine } from "./anchors";
import { FocusManager } from "../input/focus";
import type { KeyEvent } from "../input/keys";
import { StateGroup } from "../animation/states";
import { LayerGroup, type Paint } from "./layer";
import { Transform } from "./transforms";

const REAL = { type: "real" } as const;
const ORIGINS = ["0% 0%", "50% 0%", "100% 0%", "0% 50%", "50% 50%", "100% 50%", "0% 100%", "50% 100%", "100% 100%"];

/** The QtQuick `Item`: a positioned box with children, painted as an absolutely positioned element. */
export class Item extends QObject {
  static override readonly properties: typeof QObject.properties = {
    x: REAL, y: REAL, z: REAL, width: REAL, height: REAL, implicitWidth: REAL, implicitHeight: REAL,
    opacity: { type: "real", value: 1 }, visible: { type: "bool", value: true }, enabled: { type: "bool", value: true },
    clip: { type: "bool" }, scale: { type: "real", value: 1 }, rotation: REAL, transformOrigin: { type: "int", value: 4 },
    focus: { type: "bool" }, activeFocus: { type: "bool" }, parent: { type: "var", value: null }, children: { type: "list" },
    data: { type: "list" }, resources: { type: "list" }, state: { type: "string" }, states: { type: "list" }, transitions: { type: "list" },
    smooth: { type: "bool", value: true }, antialiasing: { type: "bool" }, baselineOffset: REAL, transform: { type: "list" },
  };
  static override readonly methods: typeof QObject.methods = ["left", "right", "top", "bottom", "horizontalCenter", "verticalCenter", "baseline", "anchors", "forceActiveFocus", "mapToItem", "mapFromItem", "childAt", "childrenRect", "layer"];
  static override readonly enums: typeof QObject.enums = { TopLeft: 0, Top: 1, TopRight: 2, Left: 3, Center: 4, Right: 5, BottomLeft: 6, Bottom: 7, BottomRight: 8 };
  private static dirty = new Set<Item>();
  private static scheduled = false;

  declare x: number;
  declare y: number;
  declare width: number;
  declare height: number;
  declare implicitWidth: number;
  declare implicitHeight: number;
  declare visible: boolean;
  declare enabled: boolean;
  declare focus: boolean;
  declare activeFocus: boolean;
  declare parent: Item | null;
  declare children: Item[];
  declare z: number;

  readonly node: HTMLElement;
  readonly isFocusScope: boolean = false;
  scopedFocusItem: Item | null = null;
  private group: Anchors | null = null;
  private host: Item | null = null;
  private defaults = new Map<string, unknown>();
  private stateGroup: StateGroup | null = null;
  private styles = new Map<string, string>();
  private layerGroup: LayerGroup | null = null;
  private decorated = new Set<string>();

  constructor(tag = "div") {
    super();
    this.node = document.createElement(tag);
    this.node.style.position = "absolute";
    this.node.style.setProperty("pointer-events", "none");
    for (const [size, implicit] of [["width", "implicitWidth"], ["height", "implicitHeight"]]) {
      const property = this.property(size)!;
      property.bind(() => this.property(implicit)!.get(), implicit);
      this.defaults.set(size, property.binding);
    }
    this.repaint();
  }

  get anchors() {
    return this.group ??= new Anchors(this);
  }

  get layer() {
    if (!this.layerGroup) this.own(this.layerGroup = new LayerGroup(this));
    return this.layerGroup;
  }

  private line(line: AnchorLine["line"]): AnchorLine {
    return { item: this, line };
  }

  get left() { return this.line("left"); }
  get right() { return this.line("right"); }
  get top() { return this.line("top"); }
  get bottom() { return this.line("bottom"); }
  get horizontalCenter() { return this.line("horizontalCenter"); }
  get verticalCenter() { return this.line("verticalCenter"); }
  get baseline() { return this.line("baseline"); }

  explicit(name: string) {
    return this.property(name)!.binding !== this.defaults.get(name);
  }

  get anchored() {
    return this.group?.active ?? false;
  }

  get contentHost(): HTMLElement {
    return this.node;
  }

  override adopt(child: QObject) {
    if (child instanceof Item) child.parent = this;
    else this.own(child);
    const handler = child as QObject & { attachHandler?: unknown };
    if (typeof handler.attachHandler === "function") handler.attachHandler(this);
  }

  override changed(name: string) {
    super.changed(name);
    if (name === "parent") this.reparent();
    if (name === "transform") for (const transform of this.transforms()) transform.owners.add(this);
    if (name === "focus" || name === "parent" && this.property("focus")!.peek()) FocusManager.focusChanged(this);
    this.repaint();
  }

  private reparent() {
    const parent = this.parent, previous = this.host;
    if (previous) previous.property("children")!.store((previous.property("children")!.peek() as Item[]).filter(child => child !== this));
    this.host = parent;
    if (!parent) {
      this.node.remove();
      return;
    }
    parent.contentHost.appendChild(this.node);
    parent.property("children")!.store([...parent.property("children")!.peek() as Item[], this]);
  }

  repaint() {
    Item.dirty.add(this);
    if (Item.scheduled) return;
    Item.scheduled = true;
    queueMicrotask(() => Item.flush());
  }

  static flush() {
    Item.scheduled = false;
    const items = [...Item.dirty];
    Item.dirty.clear();
    Cell.untracked(() => {
      for (const item of items) {
        if (item.destroyed) continue;
        item.paint();
        item.decorate();
      }
    });
  }

  protected css(name: string, value: string) {
    if (this.styles.get(name) === value) return;
    this.styles.set(name, value);
    this.node.style.setProperty(name, value);
  }

  protected decorations(): Paint {
    return this.layerGroup?.paint() ?? {};
  }

  private decorate() {
    const paint = this.decorations();
    for (const name of this.decorated) if (!(name in paint)) this.css(name, "");
    for (const [name, value] of Object.entries(paint)) this.css(name, value);
    this.decorated = new Set(Object.keys(paint));
  }

  protected read<T>(name: string): T {
    return this.property(name)!.peek() as T;
  }

  protected paint() {
    const scale = Object.hasOwn(this, "scale") ? 1 : this.read<number>("scale"), rotation = this.read<number>("rotation");
    this.css("left", `${this.read<number>("x")}px`);
    this.css("top", `${this.read<number>("y")}px`);
    this.css("width", `${Math.max(0, this.read<number>("width"))}px`);
    this.css("height", `${Math.max(0, this.read<number>("height"))}px`);
    this.css("opacity", String(this.read<number>("opacity")));
    this.css("display", this.read<boolean>("visible") ? "block" : "none");
    this.css("z-index", String(Math.round(this.read<number>("z"))));
    this.css("overflow", this.read<boolean>("clip") ? "hidden" : "visible");
    const transforms = this.transforms(), origin = ORIGINS[this.read<number>("transformOrigin")] ?? "50% 50%";
    if (!transforms.length) {
      this.css("transform", scale === 1 && rotation === 0 ? "none" : `scale(${scale}) rotate(${rotation}deg)`);
      this.css("transform-origin", origin);
      return;
    }
    const [ox, oy] = origin.split(" ").map((part, index) => parseFloat(part) / 100 * (index ? this.read<number>("height") : this.read<number>("width")));
    const own = scale === 1 && rotation === 0 ? "" : `translate(${ox}px, ${oy}px) rotate(${rotation}deg) scale(${scale}) translate(${-ox}px, ${-oy}px)`;
    this.css("transform", [...transforms.map(transform => transform.css()).reverse(), own].join(" ").trim() || "none");
    this.css("transform-origin", "0 0");
  }

  private transforms() {
    const value = this.read<unknown>("transform");
    return (Array.isArray(value) ? value : value ? [value] : []).filter((item): item is Transform => item instanceof Transform);
  }

  override componentComplete() {
    super.componentComplete();
    const states = this.property("states")!.peek() as unknown[];
    if (states.length || this.read<string>("state")) this.stateGroup = new StateGroup(this);
    this.layerGroup?.start();
  }

  forceActiveFocus() {
    for (let item: Item | null = this; item; item = item.parent) item.focus = true;
  }

  mapToItem(target: Item | null, x: number, y: number) {
    const [fromX, fromY] = this.origin(), [toX, toY] = target ? target.origin() : [0, 0];
    return { x: x + fromX - toX, y: y + fromY - toY };
  }

  mapFromItem(source: Item | null, x: number, y: number) {
    const [fromX, fromY] = source ? source.origin() : [0, 0], [toX, toY] = this.origin();
    return { x: x + fromX - toX, y: y + fromY - toY };
  }

  private origin(): [number, number] {
    let x = 0, y = 0;
    for (let item: Item | null = this; item; item = item.parent) {
      x += item.x;
      y += item.y;
    }
    return [x, y];
  }

  get childrenRect() {
    const children = (this.property("children")!.get() as Item[]).filter(child => child.visible);
    if (!children.length) return { x: 0, y: 0, width: 0, height: 0 };
    const left = Math.min(...children.map(child => child.x)), top = Math.min(...children.map(child => child.y));
    const right = Math.max(...children.map(child => child.x + child.width)), bottom = Math.max(...children.map(child => child.y + child.height));
    return { x: left, y: top, width: right - left, height: bottom - top };
  }

  childAt(x: number, y: number) {
    return [...this.children].reverse().find(child => child.visible && x >= child.x && y >= child.y && x < child.x + child.width && y < child.y + child.height) ?? null;
  }

  keyPressed(_event: KeyEvent) {}

  override destroy() {
    if (this.destroyed) return;
    for (const child of [...this.children]) child.destroy();
    this.group?.destroy();
    this.stateGroup?.dispose();
    super.destroy();
    this.parent = null;
  }
}
QObject.install(Item);

/** An item whose focused child keeps its focus when the scope itself loses and regains focus. */
export class FocusScope extends Item {
  override readonly isFocusScope = true;
}
QObject.install(FocusScope);
