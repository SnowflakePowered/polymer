import { Cell, Effect } from "../engine/reactive";
import { QObject } from "../engine/object";
import type { Item } from "./item";

export type AnchorLine = Readonly<{ item: Item; line: "left" | "right" | "top" | "bottom" | "horizontalCenter" | "verticalCenter" | "baseline" }>;
type Axis = Readonly<{ start: "left" | "top"; end: "right" | "bottom"; center: "horizontalCenter" | "verticalCenter"; position: "x" | "y"; size: "width" | "height" }>;

const HORIZONTAL: Axis = { start: "left", end: "right", center: "horizontalCenter", position: "x", size: "width" };
const VERTICAL: Axis = { start: "top", end: "bottom", center: "verticalCenter", position: "y", size: "height" };
const LINE = { type: "var", value: null } as const;
const MARGIN = { type: "real" } as const;

/** The `anchors` group of an item, which positions and sizes it against its parent or siblings. */
export class Anchors extends QObject {
  static override readonly properties: typeof QObject.properties = {
    fill: LINE, centerIn: LINE, left: LINE, right: LINE, top: LINE, bottom: LINE, horizontalCenter: LINE, verticalCenter: LINE, baseline: LINE,
    margins: MARGIN, leftMargin: MARGIN, rightMargin: MARGIN, topMargin: MARGIN, bottomMargin: MARGIN,
    horizontalCenterOffset: MARGIN, verticalCenterOffset: MARGIN, alignWhenCentered: { type: "bool", value: true },
  };
  declare fill: Item | null;
  declare centerIn: Item | null;
  readonly suspended = new Cell(false);
  private effects: Effect[] = [];

  constructor(readonly item: Item) {
    super();
    for (const side of ["left", "right", "top", "bottom"]) this.property(`${side}Margin`)!.bind(() => this.property("margins")!.get(), "margins");
  }

  override changed(name: string) {
    super.changed(name);
    if (this.effects.length || !Anchors.LINES.has(name)) return;
    this.effects = [HORIZONTAL, VERTICAL].map(axis => new Effect(() => this.layout(axis), "anchors", true));
    for (const effect of this.effects) effect.evaluate();
  }

  private static readonly LINES = new Set(["fill", "centerIn", "left", "right", "top", "bottom", "horizontalCenter", "verticalCenter"]);

  private value(name: string) {
    return this.property(name)!.get();
  }

  private line(axis: Axis, edge: "start" | "end" | "center"): AnchorLine | null {
    const fill = this.fill, centerIn = this.centerIn;
    if (fill && edge !== "center") return { item: fill, line: axis[edge] };
    if (centerIn && edge === "center") return { item: centerIn, line: axis.center };
    return this.value(axis[edge]) as AnchorLine | null;
  }

  private coordinate(anchor: AnchorLine, axis: Axis) {
    const target = anchor.item, base = target === this.item.parent ? 0 : (target[axis.position] as number);
    const size = target[axis.size] as number;
    if (anchor.line === axis.start) return base;
    if (anchor.line === axis.end) return base + size;
    return base + size / 2;
  }

  private layout(axis: Axis) {
    if (this.suspended.read()) return;
    const start = this.line(axis, "start"), end = this.line(axis, "end"), center = this.line(axis, "center");
    if (!start && !end && !center) return;
    const startMargin = this.value(`${axis.start}Margin`) as number, endMargin = this.value(`${axis.end}Margin`) as number;
    const item = this.item, position = item.property(axis.position)!, size = item.property(axis.size)!;
    const first = start ? this.coordinate(start, axis) + startMargin : 0;
    if (start && end) {
      size.unbind();
      const extent = Math.max(0, this.coordinate(end, axis) - endMargin - first);
      Cell.untracked(() => size.store(extent));
    }
    const offset = this.value(axis === HORIZONTAL ? "horizontalCenterOffset" : "verticalCenterOffset") as number;
    const length = size.get() as number;
    const result = start ? first : end ? this.coordinate(end, axis) - endMargin - length : this.coordinate(center!, axis) - length / 2 + offset;
    Cell.untracked(() => position.store(result));
  }

  governs(position: "x" | "y") {
    const axis = position === "x" ? HORIZONTAL : VERTICAL;
    return Cell.untracked(() => !!(this.line(axis, "start") || this.line(axis, "end") || this.line(axis, "center")));
  }

  get active() {
    return this.effects.length > 0;
  }

  override destroy() {
    for (const effect of this.effects) effect.dispose();
    super.destroy();
  }
}
QObject.install(Anchors);
