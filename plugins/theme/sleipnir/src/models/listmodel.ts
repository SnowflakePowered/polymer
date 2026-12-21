import { QObject } from "../engine/object";
import { Context } from "../engine/context";
import { Cell } from "../engine/reactive";
import { ViewAttached } from "../views/view";

/** One row of a `ListModel`, whose roles are whatever properties it was given. */
export class ListElement extends QObject {
  accept(name: string, evaluate: () => unknown) {
    this.assignRole(name, evaluate());
  }

  #roles: string[] = [];

  roleNames() {
    return this.#roles;
  }

  assignRole(name: string, value: unknown) {
    if (!this.hasMember(name)) {
      this.declare(name, { type: "var" });
      this.#roles.push(name);
    }
    this.property(name)!.set(value);
  }

  static from(values: Readonly<Record<string, unknown>>) {
    const element = new ListElement();
    const entries = values instanceof QObject ? values.propertyNames().map(name => [name, values.property(name)!.peek()] as const) : Object.entries(values);
    for (const [name, value] of entries) element.assignRole(name, value);
    return element;
  }
}
QObject.install(ListElement);

/** QtQml `ListModel`: rows declared as `ListElement` children or added from script. */
export class ListModel extends QObject {
  static override readonly properties: typeof QObject.properties = { count: { type: "int" }, dynamicRoles: { type: "bool" } };
  static override readonly methods: typeof QObject.methods = ["get", "append", "insert", "remove", "clear", "set", "setProperty", "move"];
  private rows = new Cell<readonly ListElement[]>([]);
  private declaredRows: ListElement[] = [];
  private roles = new Set<string>();

  override adopt(child: QObject) {
    if (child instanceof ListElement) this.declaredRows.push(child);
    else super.adopt(child);
  }

  override componentComplete() {
    super.componentComplete();
    if (this.declaredRows.length) this.update([...this.rows.peek(), ...this.declaredRows.splice(0)]);
  }

  private update(rows: readonly ListElement[]) {
    const known = this.roles.size;
    for (const row of rows) for (const name of row.roleNames()) this.roles.add(name);
    for (const row of rows) for (const name of this.roles) if (!row.hasMember(name)) row.assignRole(name, undefined);
    this.rows.write(rows);
    this.property("count")!.store(rows.length);
    if (known && this.roles.size > known) Context.roles.write(Context.roles.peek() + 1);
  }

  private elements(values: unknown) {
    return (Array.isArray(values) ? values : [values]).map(value => ListElement.from(value as Record<string, unknown>));
  }

  get(index: number) {
    return this.rows.read()[index];
  }

  append(values: unknown) {
    this.update([...this.rows.peek(), ...this.elements(values)]);
  }

  insert(index: number, values: unknown) {
    const rows = [...this.rows.peek()];
    rows.splice(index, 0, ...this.elements(values));
    this.update(rows);
  }

  remove(index: number, count = 1) {
    const rows = [...this.rows.peek()];
    rows.splice(index, count);
    this.update(rows);
  }

  clear() {
    this.update([]);
  }

  set(index: number, values: Record<string, unknown>) {
    const row = this.rows.peek()[index];
    if (!row) return this.append(values);
    for (const [name, value] of Object.entries(values)) row.assignRole(name, value);
  }

  setProperty(index: number, name: string, value: unknown) {
    this.rows.peek()[index]?.assignRole(name, value);
  }

  move(from: number, to: number, count = 1) {
    const rows = [...this.rows.peek()], moved = rows.splice(from, count);
    rows.splice(to, 0, ...moved);
    this.update(rows);
  }
}
QObject.install(ListModel);

export class ItemModelAttached extends QObject {
  static override readonly properties: typeof QObject.properties = { index: { type: "int", value: -1 } };
}
QObject.install(ItemModelAttached);

/** QtQml.Models `ObjectModel`: a model whose rows are the items declared inside it, shown by a view as they are. */
export class ItemModel extends QObject {
  static override readonly properties: typeof QObject.properties = { count: { type: "int" } };
  static override readonly methods: typeof QObject.methods = ["get"];
  private items = new Cell<readonly QObject[]>([]);

  static attach(object: QObject) {
    return object.attachments.get("ObjectModel") ?? null;
  }

  override adopt(child: QObject) {
    const items = [...this.items.peek(), child];
    const attached = new ItemModelAttached();
    attached.property("index")!.store(items.length - 1);
    child.attachments.set("ObjectModel", attached);
    const view = new ViewAttached();
    for (const name of ["ListView", "GridView", "PathView"]) child.attachments.set(name, view);
    this.own(child);
    this.items.write(items);
    this.property("count")!.store(items.length);
  }

  get(index: number) {
    return this.items.read()[index];
  }
}
QObject.install(ItemModel);
