import { QmlComponent } from "../engine/builder";
import { QObject } from "../engine/object";
import { Cell, Effect } from "../engine/reactive";
import { Item } from "../items/item";
import { ItemModel } from "../models/listmodel";

/** The model data a delegate sees: `index`, `modelData`, `model`, and the roles of `modelData` when it is an object. */
export class ModelData extends QObject {
  static override readonly properties: typeof QObject.properties = { index: { type: "int" }, modelData: { type: "var" }, model: { type: "var" } };
}
QObject.install(ModelData);

/** The `ListView`/`PathView`/`GridView` attached object of a delegate. */
export class ViewAttached extends QObject {
  static override readonly properties: typeof QObject.properties = {
    view: { type: "var", value: null }, isCurrentItem: { type: "bool" }, onPath: { type: "bool" }, delayRemove: { type: "bool" },
    section: { type: "string" }, previousSection: { type: "string" }, nextSection: { type: "string" },
  };

  static find(object: QObject, name: string) {
    for (let current: QObject | null = object; current; current = current instanceof Item ? current.parent : null) {
      const attachment = current.attachments.get(name);
      if (attachment) return attachment;
    }
    return null;
  }
}
QObject.install(ViewAttached);

/** Reads any QML model value: a model object with `count` and `get`, an array, or a number. */
export class ModelSource {
  static count(model: unknown): number {
    if (typeof model === "number") return Math.max(0, Math.floor(model));
    if (Array.isArray(model)) return model.length;
    if (model instanceof QObject) return Number((model as unknown as { count: number }).count) || 0;
    return 0;
  }

  static get(model: unknown, index: number): unknown {
    if (typeof model === "number") return index;
    if (Array.isArray(model)) return model[index];
    if (model instanceof QObject) return (model as unknown as { get(index: number): unknown }).get(index);
    return undefined;
  }
}

/** Shared model, delegate pool and current-index handling of the item views. */
export abstract class ItemView extends Item {
  static override readonly properties: typeof QObject.properties = {
    model: { type: "var" }, delegate: { type: "Component", value: null }, currentIndex: { type: "int", value: -1 }, count: { type: "int" },
    currentItem: { type: "var", value: null }, highlightMoveDuration: { type: "int", value: -1 }, highlightRangeMode: { type: "int" },
    preferredHighlightBegin: { type: "real" }, preferredHighlightEnd: { type: "real" }, keyNavigationWraps: { type: "bool" },
    keyNavigationEnabled: { type: "bool", value: true }, interactive: { type: "bool", value: true }, snapMode: { type: "int" },
    cacheBuffer: { type: "int", value: 320 }, moving: { type: "bool" }, flicking: { type: "bool" }, highlight: { type: "Component", value: null },
    leftMargin: { type: "real" }, rightMargin: { type: "real" }, topMargin: { type: "real" }, bottomMargin: { type: "real" }, boundsMovement: { type: "int" },
  };
  static override readonly methods: typeof QObject.methods = ["incrementCurrentIndex", "decrementCurrentIndex", "itemAt", "indexAt", "positionViewAtIndex", "positionViewAtBeginning", "positionViewAtEnd", "forceLayout", "itemAtIndex", "contentItem"];
  static override readonly enums: typeof QObject.enums = { NoHighlightRange: 0, ApplyRange: 1, StrictlyEnforceRange: 2, NoSnap: 0, SnapToItem: 1, SnapOneItem: 2, Beginning: 0, Center: 1, End: 2, Visible: 3, Contain: 4, SnapPosition: 5 };
  protected abstract readonly attachedName: string;
  override readonly isFocusScope = true;
  protected readonly pool = new Map<number, Item>();
  private highlightItem: Item | null = null;
  private highlightEffect = new Effect(() => this.followHighlight(), "highlight");
  protected readonly layoutEffect = new Effect(() => this.relayout(), "view", true, true);
  private stale = false;
  private countEffect = new Effect(() => this.recount(), "count");

  declare currentIndex: number;
  declare count: number;

  protected abstract layout(): void;

  private relayout() {
    Cell.untracked(() => {
      if (this.stale) this.clear();
      const count = this.count, index = this.currentIndex;
      if (count && (index < 0 || index >= count)) this.property("currentIndex")!.store(Math.min(count - 1, Math.max(0, index)));
      if (!count) this.property("currentIndex")!.store(-1);
    });
    this.stale = false;
    this.layout();
  }
  protected abstract moveTo(index: number, animate: boolean): void;

  override componentComplete() {
    super.componentComplete();
    this.countEffect.evaluate();
    this.layoutEffect.evaluate();
    this.highlightEffect.evaluate();
  }

  private recount() {
    const model = this.property("model")!.get(), count = ModelSource.count(model);
    if (count) ModelSource.get(model, 0);
    Cell.untracked(() => {
      if (this.completed && this.pool.size > 0) this.stale = true;
      this.property("count")!.store(count);
      if (this.completed) this.layoutEffect.invalidate();
    });
  }

  override changed(name: string) {
    super.changed(name);
    if ((name === "model" || name === "delegate") && this.pool.size) {
      this.clear();
      if (this.completed) this.layoutEffect.evaluate();
    }
    if (name === "model" && this.completed) this.property("currentIndex")!.store(ModelSource.count(this.property("model")!.peek()) ? 0 : -1);
    if (name === "currentIndex") this.currentChanged();
  }

  private currentChanged() {
    const index = this.currentIndex;
    for (const [position, item] of this.pool) (item.attachments.get(this.attachedName) as ViewAttached).property("isCurrentItem")!.store(position === index);
    this.property("currentItem")!.store(this.pool.get(index) ?? null);
    this.pool.get(index)?.property("focus")!.set(true);
    if (this.completed) this.moveTo(index, true);
  }

  private followHighlight() {
    const component = this.property("highlight")!.get(), current = this.property("currentItem")!.get() as Item | null;
    if (!this.highlightItem && component instanceof QmlComponent) this.highlightItem = Cell.untracked(() => component.create(this.delegateParent)) as Item;
    if (!this.highlightItem || !current) return;
    const x = current.x, y = current.y, highlight = this.highlightItem;
    Cell.untracked(() => {
      highlight.property("x")!.store(x);
      highlight.property("y")!.store(y);
    });
  }

  private discard(item: Item) {
    if (item.attachments.has("ObjectModel")) item.parent = null;
    else item.destroy();
  }

  protected clear() {
    for (const item of this.pool.values()) this.discard(item);
    this.pool.clear();
  }

  protected configure(_attached: ViewAttached) {}

  private adopted(model: ItemModel, index: number, attached: ViewAttached) {
    const item = model.get(index);
    if (!(item instanceof Item)) return null;
    const existing = item.attachments.get(this.attachedName);
    if (existing instanceof ViewAttached) Object.assign(existing, { view: this, isCurrentItem: index === this.currentIndex });
    else item.attachments.set(this.attachedName, attached);
    item.parent = this.delegateParent;
    return item;
  }

  protected ensure(index: number) {
    const existing = this.pool.get(index);
    if (existing) return existing;
    const delegate = this.property("delegate")!.peek(), model = this.property("model")!.peek(), data = new ModelData();
    if (!(delegate instanceof QmlComponent) && !(model instanceof ItemModel) || index >= ModelSource.count(model)) return null;
    const attached = new ViewAttached();
    Object.assign(attached, { view: this, isCurrentItem: index === this.currentIndex });
    this.configure(attached);
    const item = model instanceof ItemModel ? Cell.untracked(() => this.adopted(model, index, attached)) : this.instance(delegate, model, index, data, attached);
    if (!(item instanceof Item)) return null;
    if (!item.property("z")!.peek()) Cell.untracked(() => item.property("z")!.set(1));
    this.pool.set(index, item);
    if (index === this.currentIndex) {
      this.property("currentItem")!.store(item);
      Cell.untracked(() => item.property("focus")!.set(true));
    }
    return item;
  }

  private instance(delegate: unknown, model: unknown, index: number, data: ModelData, attached: ViewAttached) {
    if (!(delegate instanceof QmlComponent)) return null;
    const value = ModelSource.get(model, index);
    if (value === undefined && model instanceof QObject) return null;
    Object.assign(data, { index, modelData: value, model: value });
    const item = Cell.untracked(() => delegate.create(this.delegateParent, data, object => object.attachments.set(this.attachedName, attached)));
    item.own(data);
    return item;
  }

  protected get delegateParent(): Item {
    return this;
  }

  get contentItem(): Item {
    return this.delegateParent;
  }

  protected release(keep: ReadonlySet<number>) {
    for (const [index, item] of this.pool) {
      if (keep.has(index)) continue;
      this.discard(item);
      this.pool.delete(index);
    }
  }

  protected step(direction: 1 | -1, wraps: boolean) {
    const count = this.count, index = this.currentIndex + direction;
    if (!count) return false;
    const next = wraps ? (index + count) % count : Math.min(count - 1, Math.max(0, index));
    if (next === this.currentIndex) return false;
    this.currentIndex = next;
    return true;
  }

  incrementCurrentIndex() {
    this.step(1, !!this.property("keyNavigationWraps")!.peek());
  }

  decrementCurrentIndex() {
    this.step(-1, !!this.property("keyNavigationWraps")!.peek());
  }

  itemAt() {
    return null;
  }

  itemAtIndex(index: number) {
    return this.pool.get(index) ?? null;
  }

  indexAt() {
    return -1;
  }

  positionViewAtIndex(index: number) {
    this.moveTo(index, false);
  }

  positionViewAtBeginning() {
    this.moveTo(0, false);
  }

  positionViewAtEnd() {
    this.moveTo(this.count - 1, false);
  }

  forceLayout() {
    this.layoutEffect.evaluate();
  }

  override destroy() {
    this.layoutEffect.dispose();
    this.countEffect.dispose();
    this.highlightEffect.dispose();
    this.clear();
    super.destroy();
  }
}
QObject.install(ItemView);
