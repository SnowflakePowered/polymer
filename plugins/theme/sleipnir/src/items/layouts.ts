import { QObject } from "../engine/object";
import { Cell, Effect } from "../engine/reactive";
import { Item } from "./item";
import { Repeater } from "./loader";

const REAL = { type: "real" } as const;
const MARGINS = ["leftMargin", "rightMargin", "topMargin", "bottomMargin"];

type Hint = { start: number; span: number; minimum: number; preferred: number; maximum: number; fill: boolean; before: number; after: number };
type Axis = { sizes: number[]; offsets: number[]; implicit: number };
type Cellular = { item: Item; layout: LayoutAttached | null; row: number; column: number; rowSpan: number; columnSpan: number };

/** The `Layout` attached object: size hints, fill flags, alignment, margins and grid cell of an item inside a QtQuick layout. */
export class LayoutAttached extends QObject {
  static override readonly properties: typeof QObject.properties = {
    minimumWidth: REAL, minimumHeight: REAL, preferredWidth: { type: "real", value: -1 }, preferredHeight: { type: "real", value: -1 },
    maximumWidth: { type: "real", value: Infinity }, maximumHeight: { type: "real", value: Infinity },
    fillWidth: { type: "bool" }, fillHeight: { type: "bool" }, alignment: { type: "int" },
    row: { type: "int", value: -1 }, column: { type: "int", value: -1 }, rowSpan: { type: "int", value: 1 }, columnSpan: { type: "int", value: 1 },
    margins: REAL, leftMargin: REAL, rightMargin: REAL, topMargin: REAL, bottomMargin: REAL,
  };

  constructor(layout: boolean) {
    super();
    if (layout) for (const name of ["fillWidth", "fillHeight"]) this.property(name)!.store(true);
    for (const name of MARGINS) this.property(name)!.bind(() => this.property("margins")!.get(), "margins");
  }

  static attach(object: QObject) {
    return object.attached("Layout", () => new LayoutAttached(object instanceof GridLayout));
  }

  read(name: string) {
    return this.property(name)!.get();
  }
}
QObject.install(LayoutAttached);

/** QtQuick.Layouts `GridLayout`, and the base of `RowLayout` and `ColumnLayout`: sizes children from their `Layout` hints and stretches the ones that fill. */
export class GridLayout extends Item {
  static override readonly properties: typeof QObject.properties = {
    rows: { type: "int", value: -1 }, columns: { type: "int", value: -1 }, flow: { type: "int" },
    rowSpacing: { type: "real", value: 5 }, columnSpacing: { type: "real", value: 5 }, layoutDirection: { type: "int" },
  };
  static override readonly enums: typeof QObject.enums = { LeftToRight: 0, TopToBottom: 1 };
  private managed: Record<string, WeakSet<Item>> = { width: new WeakSet(), height: new WeakSet() };
  private layout = new Effect(() => this.arrange(), "layout", true);

  override componentComplete() {
    super.componentComplete();
    this.layout.evaluate();
  }

  protected real(name: string) {
    return this.property(name)!.get() as number;
  }

  protected gaps() {
    return [this.real("columnSpacing"), this.real("rowSpacing")];
  }

  protected cells(items: Item[]): Cellular[] {
    const byColumn = this.real("flow") === 1, limit = this.real(byColumn ? "rows" : "columns"), taken = new Set<string>();
    let major = 0, minor = 0;
    return items.map(item => {
      const layout = LayoutAttached.attach(item);
      const rowSpan = Math.max(1, Number(layout?.read("rowSpan") ?? 1)), columnSpan = Math.max(1, Number(layout?.read("columnSpan") ?? 1));
      const span = byColumn ? rowSpan : columnSpan;
      while ((limit > 0 && minor > 0 && minor + span > limit) || taken.has(`${major}:${minor}`)) [major, minor] = minor > 0 && limit > 0 && minor + span > limit ? [major + 1, 0] : [major, minor + 1];
      const explicitRow = Number(layout?.read("row") ?? -1), explicitColumn = Number(layout?.read("column") ?? -1);
      const row = explicitRow >= 0 ? explicitRow : byColumn ? minor : major, column = explicitColumn >= 0 ? explicitColumn : byColumn ? major : minor;
      for (let r = row; r < row + rowSpan; r++) for (let c = column; c < column + columnSpan; c++) taken.add(byColumn ? `${c}:${r}` : `${r}:${c}`);
      [major, minor] = byColumn ? [column, row + rowSpan] : [row, column + columnSpan];
      return { item, layout, row, column, rowSpan, columnSpan };
    });
  }

  private hint(cell: Cellular, horizontal: boolean): Hint {
    const { item, layout } = cell, [size, Size] = horizontal ? ["width", "Width"] : ["height", "Height"];
    const [before, after] = (horizontal ? MARGINS.slice(0, 2) : MARGINS.slice(2)).map(name => Number(layout?.read(name) ?? 0));
    const minimum = Number(layout?.read(`minimum${Size}`) ?? 0), maximum = Number(layout?.read(`maximum${Size}`) ?? Infinity);
    const fixed = item.explicit(size) && !this.managed[size].has(item) ? item.property(size)!.get() as number : item.property(`implicit${Size}`)!.get() as number;
    const preferred = Number(layout?.read(`preferred${Size}`) ?? -1);
    const fill = layout ? layout.read(`fill${Size}`) : item instanceof GridLayout;
    const margins = before + after;
    return {
      start: horizontal ? cell.column : cell.row, span: horizontal ? cell.columnSpan : cell.rowSpan, fill: !!fill, before, after,
      minimum: minimum + margins, preferred: Math.max(minimum, Math.min(maximum, preferred >= 0 ? preferred : fixed)) + margins, maximum: maximum + margins,
    };
  }

  private axis(hints: Hint[], gap: number, dimension: "width" | "height"): Axis {
    const count = Math.max(0, ...hints.map(hint => hint.start + hint.span));
    const minimum = new Array<number>(count).fill(0), preferred = new Array<number>(count).fill(0);
    const maximum = new Array<number>(count).fill(0), fill = new Array<boolean>(count).fill(false);
    for (const hint of [...hints].sort((a, b) => a.span - b.span)) {
      const cells = Array.from({ length: hint.span }, (_, index) => hint.start + index), share = (total: number[], value: number) => {
        const deficit = value - cells.reduce((sum, cell) => sum + total[cell], 0) - gap * (hint.span - 1);
        if (deficit > 0) for (const cell of cells) total[cell] += deficit / hint.span;
      };
      share(minimum, hint.minimum);
      share(preferred, hint.preferred);
      for (const cell of cells) {
        fill[cell] ||= hint.fill;
        maximum[cell] = Math.max(maximum[cell], hint.fill ? hint.maximum : hint.preferred);
      }
    }
    const used = (sizes: number[]) => sizes.reduce((sum, size) => sum + size, 0) + gap * Math.max(0, count - 1);
    const sizes = [...preferred];
    const available = this.real(dimension), implicit = used(preferred);
    const extra = this.distribute(sizes, this.explicit(dimension) ? available - implicit : 0, fill.map((grows, index) => grows ? maximum[index] : preferred[index]), minimum);
    if (extra > 0) this.distribute(sizes, extra, sizes.map(() => Infinity), minimum);
    const offsets = sizes.map((_, index) => sizes.slice(0, index).reduce((sum, size) => sum + size + gap, 0));
    return { sizes, offsets, implicit };
  }

  private distribute(sizes: number[], extra: number, limits: number[], floors: number[]) {
    for (let pass = 0; pass < sizes.length && Math.abs(extra) > 0.01; pass++) {
      const open = sizes.flatMap((size, index) => extra > 0 ? size < limits[index] ? [index] : [] : size > floors[index] ? [index] : []);
      if (!open.length) return extra;
      const weights = open.map(index => extra > 0 ? sizes[index] : sizes[index] - floors[index]);
      const total = weights.reduce((sum, value) => sum + value, 0);
      let spent = 0;
      for (const [slot, index] of open.entries()) {
        const share = total ? weights[slot] / total : 1 / open.length;
        const next = Math.max(floors[index], Math.min(limits[index], sizes[index] + extra * share));
        spent += next - sizes[index];
        sizes[index] = next;
      }
      extra -= spent;
    }
    return extra;
  }

  private arrange() {
    const cells = this.cells((this.property("children")!.get() as Item[]).filter(child => !(child instanceof Repeater) && child.visible));
    const [columnGap, rowGap] = this.gaps();
    const hints = cells.map(cell => [this.hint(cell, true), this.hint(cell, false)]);
    const alignments = cells.map(cell => Number(cell.layout?.read("alignment") ?? 0));
    const mirror = this.real("layoutDirection") === 1 ? this.real("width") : null;
    const columns = this.axis(hints.map(([hint]) => hint), columnGap, "width");
    const rows = this.axis(hints.map(([, hint]) => hint), rowGap, "height");
    Cell.untracked(() => {
      cells.forEach((cell, index) => this.fit(cell.item, hints[index], alignments[index], [columns, rows], [columnGap, rowGap], mirror));
      this.property("implicitWidth")!.store(columns.implicit);
      this.property("implicitHeight")!.store(rows.implicit);
    });
  }

  private fit(item: Item, [across, down]: Hint[], alignment: number, [columns, rows]: Axis[], [columnGap, rowGap]: number[], mirror: number | null) {
    const [start, width] = this.span(across, columns, columnGap, alignment & 2 ? 1 : alignment & 4 ? 0.5 : 0), x = mirror === null ? start : mirror - start - width;
    const [y, height] = this.span(down, rows, rowGap, alignment & 0x20 ? 0 : alignment & 0x40 ? 1 : 0.5);
    for (const name of ["width", "height"]) {
      if (item.explicit(name)) continue;
      item.property(name)!.unbind();
      this.managed[name].add(item);
    }
    for (const [name, value] of [["x", x], ["y", y], ["width", width], ["height", height]] as const) item.property(name)!.store(value);
  }

  private span(hint: Hint, axis: Axis, gap: number, position: number) {
    const room = axis.sizes.slice(hint.start, hint.start + hint.span).reduce((sum, size) => sum + size, 0) + gap * (hint.span - 1);
    const outer = Math.max(hint.minimum, Math.min(room, hint.fill ? hint.maximum : hint.preferred));
    return [axis.offsets[hint.start] + hint.before + (room - outer) * position, Math.max(0, outer - hint.before - hint.after)];
  }

  override destroy() {
    this.layout.dispose();
    super.destroy();
  }
}
QObject.install(GridLayout);

/** QtQuick.Layouts `RowLayout`: a one-row grid layout spaced by `spacing`. */
export class RowLayout extends GridLayout {
  static override readonly properties: typeof QObject.properties = { spacing: { type: "real", value: 5 } };
  protected readonly vertical: boolean = false;

  protected override gaps() {
    return [this.real("spacing"), this.real("spacing")];
  }

  protected override cells(items: Item[]): Cellular[] {
    return items.map((item, index) => ({ item, layout: LayoutAttached.attach(item), row: this.vertical ? index : 0, column: this.vertical ? 0 : index, rowSpan: 1, columnSpan: 1 }));
  }
}
QObject.install(RowLayout);

/** QtQuick.Layouts `ColumnLayout`: a one-column grid layout spaced by `spacing`. */
export class ColumnLayout extends RowLayout {
  protected override readonly vertical = true;
}
QObject.install(ColumnLayout);
