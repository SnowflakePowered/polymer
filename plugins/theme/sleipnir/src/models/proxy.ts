import { QObject } from "../engine/object";
import { Cell, Effect } from "../engine/reactive";
import { ModelSource } from "../views/view";

type Row = Readonly<{ data: unknown; index: number }>;

export class Filter extends QObject {
  static override readonly properties: typeof QObject.properties = { enabled: { type: "bool", value: true }, inverted: { type: "bool" } };

  protected role(row: Row, name: unknown) {
    return (row.data as Record<string, unknown> | null)?.[String(name)];
  }

  protected test(_row: Row, _rows: readonly Row[]) {
    return true;
  }

  apply(rows: readonly Row[]) {
    if (!this.property("enabled")!.get()) return rows;
    const inverted = !!this.property("inverted")!.get();
    return rows.filter(row => this.test(row, rows) !== inverted);
  }
}
QObject.install(Filter);

export class ValueFilter extends Filter {
  static override readonly properties: typeof QObject.properties = { roleName: { type: "string" }, value: { type: "var" } };

  protected override test(row: Row) {
    const value = this.property("value")!.get();
    return value === undefined || this.role(row, this.property("roleName")!.get()) == value;
  }
}
QObject.install(ValueFilter);

export class RegExpFilter extends Filter {
  static override readonly properties: typeof QObject.properties = { roleName: { type: "string" }, pattern: { type: "string" }, caseSensitivity: { type: "int", value: 1 }, syntax: { type: "int" } };

  protected override test(row: Row) {
    const pattern = String(this.property("pattern")!.get());
    try {
      return new RegExp(pattern, this.property("caseSensitivity")!.get() ? "" : "i").test(String(this.role(row, this.property("roleName")!.get()) ?? ""));
    } catch {
      return true;
    }
  }
}
QObject.install(RegExpFilter);

export class RangeFilter extends Filter {
  static override readonly properties: typeof QObject.properties = {
    roleName: { type: "string" }, minimumValue: { type: "var" }, maximumValue: { type: "var" },
    minimumInclusive: { type: "bool", value: true }, maximumInclusive: { type: "bool", value: true },
  };

  protected override test(row: Row) {
    const value = Number(this.role(row, this.property("roleName")!.get())), min = this.property("minimumValue")!.get(), max = this.property("maximumValue")!.get();
    const lower = min === undefined || min === null || (this.property("minimumInclusive")!.get() ? value >= Number(min) : value > Number(min));
    const upper = max === undefined || max === null || (this.property("maximumInclusive")!.get() ? value <= Number(max) : value < Number(max));
    return lower && upper;
  }
}
QObject.install(RangeFilter);

export class IndexFilter extends Filter {
  static override readonly properties: typeof QObject.properties = { minimumIndex: { type: "var" }, maximumIndex: { type: "var" } };

  private bound(name: string, count: number) {
    const value = this.property(name)!.get();
    if (value === undefined || value === null) return null;
    const index = Number(value);
    return index < 0 ? count + index : index;
  }

  protected override test(row: Row, rows: readonly Row[]) {
    const count = rows.length, position = rows.indexOf(row), min = this.bound("minimumIndex", count), max = this.bound("maximumIndex", count);
    return (min === null || position >= min) && (max === null || position <= max);
  }
}
QObject.install(IndexFilter);

export class ExpressionFilter extends Filter {
  static override readonly properties: typeof QObject.properties = { expression: { type: "var" } };
  static readonly rowScripts = ["expression"];

  protected override test(row: Row) {
    const expression = this.property("expression")!.get();
    if (typeof expression !== "function") return true;
    const model = Object.create(row.data as object);
    model.index = row.index;
    return !!expression(model, row.index);
  }
}
QObject.install(ExpressionFilter);

class FilterGroup extends Filter {
  static override readonly properties: typeof QObject.properties = { filters: { type: "list" } };

  override adopt(child: QObject) {
    if (child instanceof Filter) this.property("filters")!.store([...this.property("filters")!.peek() as Filter[], child]);
    this.own(child);
  }

  protected children() {
    return (this.property("filters")!.get() as Filter[]).filter(filter => filter.property("enabled")!.get());
  }
}

export class AllOf extends FilterGroup {
  protected override test(row: Row, rows: readonly Row[]) {
    return this.children().every(filter => filter.apply(rows).includes(row));
  }
}
QObject.install(AllOf);

export class AnyOf extends FilterGroup {
  protected override test(row: Row, rows: readonly Row[]) {
    const children = this.children();
    return !children.length || children.some(filter => filter.apply(rows).includes(row));
  }
}
QObject.install(AnyOf);

export class Sorter extends QObject {
  static override readonly properties: typeof QObject.properties = { enabled: { type: "bool", value: true }, sortOrder: { type: "int" }, priority: { type: "int" } };

  protected value(row: Row): unknown {
    return row.index;
  }

  private static comparable(value: unknown) {
    if (value instanceof Date) return Number.isNaN(value.getTime()) ? -Infinity : value.getTime();
    if (typeof value === "boolean") return Number(value);
    return value ?? "";
  }

  compare(a: Row, b: Row) {
    const left = Sorter.comparable(this.value(a)), right = Sorter.comparable(this.value(b));
    const order = typeof left === "string" || typeof right === "string" ? String(left).localeCompare(String(right)) : Number(left) - Number(right);
    return this.property("sortOrder")!.get() ? -order : order;
  }
}
QObject.install(Sorter);

export class RoleSorter extends Sorter {
  static override readonly properties: typeof QObject.properties = { roleName: { type: "string" } };

  protected override value(row: Row) {
    return (row.data as Record<string, unknown> | null)?.[String(this.property("roleName")!.get())];
  }
}
QObject.install(RoleSorter);

export class StringSorter extends RoleSorter {
  static override readonly properties: typeof QObject.properties = { caseSensitivity: { type: "int" }, ignorePunctation: { type: "bool" }, numericMode: { type: "bool" } };

  protected override value(row: Row) {
    const value = String(super.value(row) ?? "");
    return this.property("caseSensitivity")!.get() ? value : value.toLowerCase();
  }
}
QObject.install(StringSorter);

/** `SortFilterProxyModel`: a filtered and sorted view of another model, recomputed when anything it read changes. */
export class SortFilterProxyModel extends QObject {
  static override readonly properties: typeof QObject.properties = {
    sourceModel: { type: "var", value: null }, filters: { type: "list" }, sorters: { type: "list" }, count: { type: "int" }, delayed: { type: "bool" },
  };
  static override readonly methods: typeof QObject.methods = ["get", "mapToSource", "mapFromSource", "toVarArray"];
  private rows = new Cell<readonly Row[]>([]);
  private effect = new Effect(() => this.recompute(), "proxy");

  private list(name: string) {
    const value = this.property(name)!.get();
    return Array.isArray(value) ? value : value ? [value] : [];
  }

  private recompute() {
    const source = this.property("sourceModel")!.get(), count = ModelSource.count(source);
    let rows: readonly Row[] = Array.from({ length: count }, (_, index) => ({ data: ModelSource.get(source, index), index }));
    for (const filter of this.list("filters")) if (filter instanceof Filter) rows = filter.apply(rows);
    const sorters = this.list("sorters").filter((sorter): sorter is Sorter => sorter instanceof Sorter && !!sorter.property("enabled")!.get())
      .sort((a, b) => (b.property("priority")!.get() as number) - (a.property("priority")!.get() as number));
    if (sorters.length) rows = [...rows].sort((a, b) => sorters.reduce((result, sorter) => result || sorter.compare(a, b), 0) || a.index - b.index);
    Cell.untracked(() => {
      this.rows.write(rows);
      this.property("count")!.store(rows.length);
    });
  }

  override componentComplete() {
    super.componentComplete();
    this.effect.evaluate();
  }

  get(index: number) {
    return this.rows.read()[index]?.data;
  }

  mapToSource(index: number) {
    return this.rows.read()[index]?.index ?? -1;
  }

  mapFromSource(index: number) {
    return this.rows.read().findIndex(row => row.index === index);
  }

  toVarArray() {
    return this.rows.read().map(row => row.data);
  }

  override destroy() {
    this.effect.dispose();
    super.destroy();
  }
}
QObject.install(SortFilterProxyModel);
