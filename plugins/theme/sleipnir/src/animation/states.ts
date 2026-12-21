import { QObject, type Property } from "../engine/object";
import { Cell, Effect } from "../engine/reactive";
import type { Item } from "../items/item";
import { Animation, GroupAnimation, PropertyAnimation, type Track } from "./animation";
import { Easing } from "./easing";

type Saved = Readonly<{ property: Property; source: (() => unknown) | null; value: unknown }>;
type Change = Readonly<{ name: string; evaluate: () => unknown; literal: boolean }>;
type Geometry = [number, number, number, number];
const GEOMETRY = ["x", "y", "width", "height"] as const;

abstract class StateChange extends QObject {
  protected saved: Saved[] = [];

  abstract affected(): Property[];
  abstract apply(): void;

  protected save(property: Property) {
    this.saved.push({ property, source: property.source, value: property.peek() });
  }

  revert() {
    for (const { property, source, value } of this.saved.reverse()) {
      if (source) property.bind(source, "state");
      else property.set(value);
    }
    this.saved = [];
  }
}

export class PropertyChanges extends StateChange {
  static override readonly properties: typeof QObject.properties = { target: { type: "var", value: null }, explicit: { type: "bool" }, restoreEntryValues: { type: "bool", value: true } };
  private changes: Change[] = [];

  accept(name: string, evaluate: () => unknown, literal: boolean) {
    this.changes.push({ name, evaluate, literal });
  }

  private get target() {
    return this.property("target")!.peek() as QObject | null;
  }

  private resolve(name: string) {
    const path = name.split("."), last = path.pop()!;
    let holder: unknown = this.target;
    for (const segment of path) holder = holder instanceof QObject ? (holder as unknown as Record<string, unknown>)[segment] : null;
    return holder instanceof QObject ? holder.property(last) : undefined;
  }

  affected() {
    return this.changes.map(change => this.resolve(change.name)).filter((property): property is Property => !!property);
  }

  apply() {
    for (const change of this.changes) {
      const property = this.resolve(change.name);
      if (!property) continue;
      this.save(property);
      if (change.literal || this.property("explicit")!.peek()) property.set(change.evaluate());
      else property.bind(change.evaluate, `state ${change.name}`);
    }
  }
}
QObject.install(PropertyChanges);

export class AnchorSet extends QObject {
  static override readonly properties: typeof QObject.properties = Object.fromEntries(["left", "right", "top", "bottom", "horizontalCenter", "verticalCenter", "baseline", "fill", "centerIn"].map(name => [name, { type: "var" }]));
  readonly assigned = new Set<string>();

  override changed(name: string) {
    super.changed(name);
    this.assigned.add(name);
  }
}
QObject.install(AnchorSet);

export class AnchorChanges extends StateChange {
  static override readonly properties: typeof QObject.properties = { target: { type: "var", value: null } };
  static override readonly methods: typeof QObject.methods = ["anchors"];
  readonly anchors = new AnchorSet();

  get item() {
    return this.property("target")!.peek() as Item | null;
  }

  affected() {
    return [];
  }

  apply() {
    const anchors = this.item?.anchors;
    if (!anchors) return;
    for (const name of this.anchors.assigned) {
      const property = anchors.property(name)!;
      this.save(property);
      property.set(this.anchors.property(name)!.peek());
    }
  }
}
QObject.install(AnchorChanges);

export class State extends QObject {
  static override readonly properties: typeof QObject.properties = { name: { type: "string" }, when: { type: "bool" }, extend: { type: "string" }, changes: { type: "list" } };

  override adopt(child: QObject) {
    if (child instanceof StateChange) this.property("changes")!.store([...this.changes, child]);
    else super.adopt(child);
  }

  get changes() {
    return this.property("changes")!.peek() as StateChange[];
  }
}
QObject.install(State);

export class AnchorAnimation extends Animation {
  static override readonly properties: typeof QObject.properties = { duration: { type: "int", value: 250 }, targets: { type: "list" } };
  static override readonly methods: typeof QObject.methods = ["easing"];
  readonly easing = new Easing();
  moves: { item: Item; from: Geometry; to: Geometry }[] = [];

  length() {
    return Math.max(0, this.property("duration")!.peek() as number);
  }

  override begin() {
    for (const move of this.moves) move.item.anchors.suspended.write(true);
  }

  seek(elapsed: number) {
    const length = this.length(), progress = this.easing.curve()(length > 0 ? Math.min(1, elapsed / length) : 1);
    for (const { item, from, to } of this.moves) GEOMETRY.forEach((name, index) => item.property(name)!.store(from[index] + (to[index] - from[index]) * progress));
  }

  override end() {
    for (const move of this.moves) move.item.anchors.suspended.write(false);
  }
}
QObject.install(AnchorAnimation);

export class Transition extends QObject {
  static override readonly properties: typeof QObject.properties = { from: { type: "string", value: "*" }, to: { type: "string", value: "*" }, reversible: { type: "bool" }, enabled: { type: "bool", value: true }, animations: { type: "list" }, running: { type: "bool" } };

  override adopt(child: QObject) {
    if (child instanceof Animation) {
      this.property("animations")!.store([...this.animations, child]);
      child.signal("stopped")!.connect(() => this.settle());
    } else super.adopt(child);
  }

  private settle() {
    const running = this.animations.some(animation => animation.property("running")!.peek());
    if (running !== this.property("running")!.peek()) this.property("running")!.set(running);
  }

  get animations() {
    return this.property("animations")!.peek() as Animation[];
  }

  private static matches(pattern: unknown, name: string) {
    return String(pattern).split(",").map(item => item.trim()).some(item => item === "*" || item === name);
  }

  accepts(from: string, to: string) {
    if (!this.property("enabled")!.peek()) return false;
    const forward = Transition.matches(this.property("from")!.peek(), from) && Transition.matches(this.property("to")!.peek(), to);
    return forward || !!this.property("reversible")!.peek() && Transition.matches(this.property("from")!.peek(), to) && Transition.matches(this.property("to")!.peek(), from);
  }

  run(tracks: Track[], moves: AnchorAnimation["moves"]) {
    for (const animation of this.animations) {
      if (animation instanceof AnchorAnimation) animation.moves = moves;
      else animation.implicit = animation instanceof PropertyAnimation ? tracks.filter(track => animation.matches(track)) : tracks;
      if (animation instanceof GroupAnimation || animation instanceof AnchorAnimation || animation.implicit.length) animation.start();
    }
    this.settle();
  }
}
QObject.install(Transition);

/** Applies an item's `states` as their `when` conditions or its `state` name change, running matching `transitions`. */
export class StateGroup {
  private current: State | null = null;
  private watcher = new Effect(() => this.update(), "states");

  constructor(private item: Item) {
    this.watcher.evaluate();
  }

  private update() {
    const states = this.item.property("states")!.get() as State[], explicit = this.item.property("state")!.get() as string;
    const named = explicit ? states.find(state => state.property("name")!.get() === explicit) : undefined;
    const next = states.find(state => state.property("when")!.get()) ?? named ?? null;
    if (next !== this.current) Cell.untracked(() => this.switchTo(next));
  }

  private switchTo(next: State | null) {
    const previous = this.current, changes = [...previous?.changes ?? [], ...next?.changes ?? []];
    const properties = [...new Set(changes.flatMap(change => change.affected()))];
    const items = [...new Set(changes.flatMap(change => change instanceof AnchorChanges && change.item ? [change.item] : []))];
    const before = new Map(properties.map(property => [property, property.peek()]));
    const geometry = (item: Item) => GEOMETRY.map(name => item.property(name)!.peek() as number) as Geometry;
    const from = new Map(items.map(item => [item, geometry(item)]));
    for (const change of previous?.changes ?? []) change.revert();
    for (const change of next?.changes ?? []) change.apply();
    this.current = next;
    const name = (state: State | null) => state ? String(state.property("name")!.peek()) : "";
    const transitions = this.item.property("transitions")!.peek();
    const transition = (Array.isArray(transitions) ? transitions : [transitions]).find(item => item instanceof Transition && item.accepts(name(previous), name(next))) as Transition | undefined;
    if (!transition || !this.item.completed) return;
    transition.run(
      properties.map(property => ({ property, from: before.get(property), to: property.peek() })),
      items.map(item => ({ item, from: from.get(item)!, to: geometry(item) })),
    );
  }

  dispose() {
    this.watcher.dispose();
  }
}
