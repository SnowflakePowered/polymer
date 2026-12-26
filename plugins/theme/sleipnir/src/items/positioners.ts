import { QObject } from "../engine/object";
import { Cell, Effect } from "../engine/reactive";
import { Item } from "./item";
import { Repeater } from "./loader";

const REAL = { type: "real" } as const;
const ALIGNMENT = { AlignLeft: 1, AlignRight: 2, AlignHCenter: 4, AlignTop: 0x20, AlignBottom: 0x40, AlignVCenter: 0x80 };

/** The base of `Column`, `Row`, `Grid` and `Flow`: places visible, non-empty children inside its padding. */
export class Positioner extends Item {
  static override readonly properties: typeof QObject.properties = {
    spacing: REAL, padding: REAL, leftPadding: REAL, rightPadding: REAL, topPadding: REAL, bottomPadding: REAL, layoutDirection: { type: "int" },
  };
  protected readonly vertical: boolean = true;
  private layout = new Effect(() => this.arrange(), "positioner", true);
  private placed: [Item, number, number][] = [];

  constructor() {
    super();
    for (const side of ["left", "right", "top", "bottom"]) this.property(`${side}Padding`)!.bind(() => this.property("padding")!.get(), "padding");
  }

  override componentComplete() {
    super.componentComplete();
    this.layout.evaluate();
  }

  protected real(name: string) {
    return this.property(name)!.get() as number;
  }

  protected insets() {
    return ["left", "right", "top", "bottom"].map(side => this.real(`${side}Padding`));
  }

  protected items() {
    return (this.property("children")!.get() as Item[]).filter(child => !(child instanceof Repeater) && child.visible && child.width && child.height);
  }

  protected place(child: Item, x: number, y: number) {
    this.placed.push([child, x, y]);
  }

  protected resize(width: number, height: number) {
    Cell.untracked(() => {
      this.property("implicitWidth")!.store(width);
      this.property("implicitHeight")!.store(height);
    });
    const placed = this.placed, mirror = this.real("layoutDirection") === 1 && !(this instanceof Column) ? this.real("width") : null;
    this.placed = [];
    Cell.untracked(() => {
      for (const [child, x, y] of placed) {
        if (!(this instanceof Column && child.anchored && child.anchors.governs("x"))) child.property("x")!.store(mirror === null ? x : mirror - x - child.width);
        if (!(this instanceof Row && child.anchored && child.anchors.governs("y"))) child.property("y")!.store(y);
      }
    });
  }

  protected arrange() {
    const spacing = this.real("spacing"), vertical = this.vertical, [left, right, top, bottom] = this.insets();
    let offset = vertical ? top : left, breadth = 0;
    const items = this.items();
    for (const child of items) {
      this.place(child, vertical ? left : offset, vertical ? offset : top);
      offset += (vertical ? child.height : child.width) + spacing;
      breadth = Math.max(breadth, vertical ? child.width : child.height);
    }
    const length = offset - (items.length ? spacing : 0) + (vertical ? bottom : right);
    this.resize(vertical ? breadth + left + right : length, vertical ? length : breadth + top + bottom);
  }

  override destroy() {
    this.layout.dispose();
    super.destroy();
  }
}
QObject.install(Positioner);

export class Column extends Positioner {}
QObject.install(Column);

export class Row extends Positioner {
  protected override readonly vertical = false;
}
QObject.install(Row);

/** QtQuick `Grid`: places children in cells sized to the widest item of each column and the tallest of each row. */
export class Grid extends Positioner {
  static override readonly properties: typeof QObject.properties = {
    rows: { type: "int" }, columns: { type: "int" }, rowSpacing: REAL, columnSpacing: REAL, flow: { type: "int" },
    horizontalItemAlignment: { type: "int", value: ALIGNMENT.AlignLeft }, verticalItemAlignment: { type: "int", value: ALIGNMENT.AlignTop },
  };
  static override readonly enums: typeof QObject.enums = { LeftToRight: 0, TopToBottom: 1, ...ALIGNMENT };

  constructor() {
    super();
    for (const name of ["rowSpacing", "columnSpacing"]) this.property(name)!.bind(() => this.property("spacing")!.get(), "spacing");
  }

  protected override arrange() {
    const items = this.items(), byColumn = this.real("flow") === 1;
    let rows = this.real("rows"), columns = this.real("columns");
    if (rows <= 0 && columns <= 0) columns = 4;
    if (columns <= 0) columns = Math.ceil(items.length / rows);
    if (rows <= 0) rows = Math.ceil(items.length / columns);
    const cells = items.map((_, index) => byColumn ? [index % rows, Math.floor(index / rows)] : [Math.floor(index / columns), index % columns]);
    const widths: number[] = [], heights: number[] = [];
    items.forEach((child, index) => {
      const [row, column] = cells[index];
      widths[column] = Math.max(widths[column] ?? 0, child.width);
      heights[row] = Math.max(heights[row] ?? 0, child.height);
    });
    const [left, right, top, bottom] = this.insets();
    const xs = this.offsets(widths, left, this.real("columnSpacing")), ys = this.offsets(heights, top, this.real("rowSpacing"));
    const horizontal = this.real("horizontalItemAlignment"), vertical = this.real("verticalItemAlignment");
    items.forEach((child, index) => {
      const [row, column] = cells[index];
      this.place(child, xs[column] + this.align(widths[column] - child.width, horizontal, 2, 4), ys[row] + this.align(heights[row] - child.height, vertical, 0x40, 0x80));
    });
    this.resize(this.extent(xs, widths, left) + right, this.extent(ys, heights, top) + bottom);
  }

  private offsets(sizes: number[], start: number, gap: number) {
    const offsets: number[] = [];
    for (let index = 0, offset = start; index < sizes.length; offset += sizes[index++] + gap) offsets.push(offset);
    return offsets;
  }

  private extent(offsets: number[], sizes: number[], start: number) {
    return sizes.length ? offsets[sizes.length - 1] + sizes[sizes.length - 1] : start;
  }

  private align(free: number, alignment: number, end: number, center: number) {
    return alignment & end ? free : alignment & center ? free / 2 : 0;
  }
}
QObject.install(Grid);

/** QtQuick `Flow`: places children side by side, wrapping to a new line when the next one would cross the edge. */
export class Flow extends Positioner {
  static override readonly properties: typeof QObject.properties = { flow: { type: "int" } };
  static override readonly enums: typeof QObject.enums = { LeftToRight: 0, TopToBottom: 1 };

  protected override arrange() {
    const byColumn = this.real("flow") === 1, spacing = this.real("spacing"), [left, right, top, bottom] = this.insets();
    const [start, across, limit] = byColumn ? [top, left, this.real("height") - bottom] : [left, top, this.real("width") - right];
    let along = start, line = across, thickness = 0, width = 0, height = 0;
    for (const child of this.items()) {
      const [size, depth] = byColumn ? [child.height, child.width] : [child.width, child.height];
      if (along > start && along + size > limit) {
        along = start;
        line += thickness + spacing;
        thickness = 0;
      }
      this.place(child, byColumn ? line : along, byColumn ? along : line);
      along += size + spacing;
      thickness = Math.max(thickness, depth);
      width = Math.max(width, (byColumn ? line + depth : along - spacing) + right);
      height = Math.max(height, (byColumn ? along - spacing : line + depth) + bottom);
    }
    this.resize(width || left + right, height || top + bottom);
  }
}
QObject.install(Flow);
