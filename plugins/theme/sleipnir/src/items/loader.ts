import { QmlComponent } from "../engine/builder";
import { Context } from "../engine/context";
import { QObject } from "../engine/object";
import { Cell, Effect } from "../engine/reactive";
import { ModelData, ModelSource } from "../views/view";
import { Item } from "./item";

/** QtQuick `Repeater`: one delegate instance per model row, created as siblings in the Repeater's parent. */
export class Repeater extends Item {
  static override readonly properties: typeof QObject.properties = { model: { type: "var" }, delegate: { type: "Component", value: null }, count: { type: "int" } };
  static override readonly signals: typeof QObject.signals = { itemAdded: ["index", "item"], itemRemoved: ["index", "item"] };
  static override readonly methods: typeof QObject.methods = ["itemAt"];
  static readonly defaultComponent = "delegate";
  private items: QObject[] = [];
  private effect = new Effect(() => this.populate(), "repeater");

  private populate() {
    const model = this.property("model")!.get(), delegate = this.property("delegate")!.get(), count = ModelSource.count(model);
    if (count) ModelSource.get(model, 0);
    const parent = this.property("parent")!.get();
    Cell.untracked(() => {
      for (const item of this.items) item.destroy();
      this.items = [];
      if (delegate instanceof QmlComponent && parent instanceof Item) {
        for (let index = 0; index < count; index++) {
          const value = ModelSource.get(model, index), data = new ModelData();
          Object.assign(data, { index, modelData: value, model: value });
          const item = delegate.create(parent, data);
          item.own(data);
          this.items.push(item);
          this.signal("itemAdded")!.emit(index, item);
        }
      }
      this.property("count")!.store(this.items.length);
    });
  }

  itemAt(index: number) {
    return this.items[index] ?? null;
  }

  override componentComplete() {
    super.componentComplete();
    this.effect.evaluate();
  }

  override destroy() {
    this.effect.dispose();
    for (const item of this.items) item.destroy();
    super.destroy();
  }
}
QObject.install(Repeater);

/** QtQuick `Loader`: creates its `sourceComponent` (or `source` file) while `active`, sized to the loader or sizing it. */
export class Loader extends Item {
  static override readonly properties: typeof QObject.properties = {
    source: { type: "string" }, sourceComponent: { type: "Component", value: null }, active: { type: "bool", value: true },
    item: { type: "var", value: null }, status: { type: "int" }, progress: { type: "real" }, asynchronous: { type: "bool" },
  };
  static override readonly signals: typeof QObject.signals = { loaded: [] };
  static override readonly methods: typeof QObject.methods = ["setSource"];
  static override readonly enums: typeof QObject.enums = { Null: 0, Ready: 1, Loading: 2, Error: 3 };
  override readonly isFocusScope = true;
  private effect = new Effect(() => this.load(), "loader");
  private sizing: Effect | null = null;

  private component(): QmlComponent | null {
    const component = this.property("sourceComponent")!.get(), source = this.property("source")!.get() as string;
    if (component instanceof QmlComponent) return component;
    const context = this.qmlContext;
    if (!source || !context) return null;
    const engine = context.file.engine, file = engine.file(engine.join(context.file.dir, source));
    return file ? new QmlComponent(engine, file.document.root, new Context(file, context)) : null;
  }

  private load() {
    const active = this.property("active")!.get(), component = active ? this.component() : null;
    Cell.untracked(() => {
      this.sizing?.dispose();
      this.sizing = null;
      (this.property("item")!.peek() as QObject | null)?.destroy();
      const item = component ? component.create(this) : null;
      this.property("item")!.store(item);
      this.property("status")!.store(item ? 1 : component === null && (this.property("source")!.peek() || this.property("sourceComponent")!.peek()) && active ? 3 : 0);
      this.property("progress")!.store(item ? 1 : 0);
      if (item instanceof Item) this.size(item);
      if (item) this.signal("loaded")!.emit();
    });
  }

  private size(item: Item) {
    this.sizing = new Effect(() => {
      for (const [size, implicit] of [["width", "implicitWidth"], ["height", "implicitHeight"]] as const) {
        if (this.explicit(size)) {
          const value = this.property(size)!.get();
          Cell.untracked(() => item.property(size)!.store(value));
        } else {
          const value = item.property(size)!.get();
          Cell.untracked(() => this.property(implicit)!.store(value));
        }
      }
    }, "loader size");
    this.sizing.evaluate();
  }

  setSource(source: string, properties: Record<string, unknown> = {}) {
    this.property("source")!.set(source);
    const item = this.property("item")!.peek();
    if (item) Object.assign(item, properties);
  }

  override componentComplete() {
    super.componentComplete();
    this.effect.evaluate();
  }

  override destroy() {
    this.effect.dispose();
    this.sizing?.dispose();
    super.destroy();
  }
}
QObject.install(Loader);
