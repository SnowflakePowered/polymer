import { QmlComponent } from "../engine/builder";
import { QObject } from "../engine/object";
import { Cell, Effect } from "../engine/reactive";
import type { Item } from "../items/item";
import { ModelSource } from "./view";

/** The context a section delegate sees: the `section` string it heads. */
export class SectionData extends QObject {
  static override readonly properties: typeof QObject.properties = { section: { type: "string" } };
}
QObject.install(SectionData);

type Start = readonly [index: number, key: string, offset: number];

/** QtQuick `ViewSection`, the `section` group of a `ListView`: groups rows by a model role and heads each group with a delegate. */
export class ViewSection extends QObject {
  static override readonly properties: typeof QObject.properties = {
    criteria: { type: "int" }, delegate: { type: "Component", value: null }, labelPositioning: { type: "int", value: 1 },
  };
  static override readonly enums: typeof QObject.enums = { FullString: 0, FirstCharacter: 1, InlineLabels: 1, CurrentLabelAtStart: 2, NextLabelAtEnd: 4 };
  private readonly role = new Cell("");
  private binding: Effect | null = null;
  private labels = new Map<number, { item: Item; data: SectionData }>();
  private starts: Start[] = [];
  private shown = new Set<number>();
  private estimate = 0;

  accept(name: string, evaluate: () => unknown) {
    if (name !== "property") return;
    this.binding?.dispose();
    this.binding = new Effect(() => {
      const role = evaluate();
      Cell.untracked(() => this.role.write(role == null ? "" : String(role)));
    }, "section.property");
    this.binding.evaluate();
  }

  keys(model: unknown, count: number) {
    const role = this.role.read(), first = this.property("criteria")!.get() === 1;
    this.starts = [];
    this.shown.clear();
    if (!role) return null;
    return Array.from({ length: count }, (_, index) => {
      const value = (ModelSource.get(model, index) as Record<string, unknown> | undefined)?.[role];
      const key = value == null ? "" : String(value);
      return first ? key.slice(0, 1) : key;
    });
  }

  head(index: number, keys: readonly string[] | null, offset: number, [low, high]: readonly [number, number], parent: Item, dimension: string) {
    if (!keys || index > 0 && keys[index] === keys[index - 1]) return offset;
    this.starts.push([index, keys[index], offset]);
    if (!((this.property("labelPositioning")!.get() as number) & 1)) return offset;
    const known = this.labels.get(index)?.item, size = known ? known.property(dimension)!.get() as number : this.estimate;
    if (offset + size < low || offset > high) return offset + size;
    this.shown.add(index);
    const item = this.label(index, keys[index], parent);
    return offset + (item ? item.property(dimension)!.get() as number : 0);
  }

  private label(index: number, key: string, parent: Item) {
    const existing = this.labels.get(index);
    if (existing) {
      Cell.untracked(() => existing.data.property("section")!.store(key));
      return existing.item;
    }
    const component = this.property("delegate")!.get();
    if (!(component instanceof QmlComponent)) return null;
    const data = new SectionData();
    data.property("section")!.store(key);
    const item = Cell.untracked(() => component.create(parent, data)) as Item;
    item.own(data);
    Cell.untracked(() => {
      if (!item.property("z")!.peek()) item.property("z")!.store(2);
    });
    this.labels.set(index, { item, data });
    return item;
  }

  place(scroll: number, parent: Item, dimension: string) {
    const sticky = (this.property("labelPositioning")!.get() as number) & 2, starts = this.starts;
    let current = -1;
    if (sticky) while (current + 1 < starts.length && starts[current + 1][2] <= scroll) current++;
    if (current >= 0) this.shown.add(starts[current][0]);
    Cell.untracked(() => {
      starts.forEach(([index, key, offset], position) => {
        const item = this.shown.has(index) ? this.label(index, key, parent) : null;
        if (!item) return;
        const size = item.property(dimension)!.peek() as number, next = starts[position + 1];
        this.estimate = size;
        const pinned = position === current ? Math.min(0, next ? next[2] - scroll - size : 0) : offset - scroll;
        item.property(dimension === "height" ? "y" : "x")!.store(pinned);
      });
      this.release();
    });
  }

  release() {
    for (const [index, { item }] of this.labels) {
      if (this.shown.has(index)) continue;
      item.destroy();
      this.labels.delete(index);
    }
  }

  clear() {
    this.shown.clear();
    this.release();
  }

  override destroy() {
    this.binding?.dispose();
    this.clear();
    super.destroy();
  }
}
QObject.install(ViewSection);
