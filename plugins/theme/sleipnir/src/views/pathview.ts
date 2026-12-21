import { Tween } from "../animation/animation";
import { QObject } from "../engine/object";
import { Cell } from "../engine/reactive";
import type { Item } from "../items/item";
import { ItemView, ViewAttached } from "./view";

type Point = [number, number];
type Stop = { length: number; attributes: Map<string, number>; percent: number | null };
export type Sample = Readonly<{ point: Point; attributes: ReadonlyMap<string, number> }>;

export class PathElement extends QObject {
  static override readonly properties: typeof QObject.properties = { x: { type: "real" }, y: { type: "real" }, relativeX: { type: "real" }, relativeY: { type: "real" }, controlX: { type: "real" }, controlY: { type: "real" } };

  points(_from: Point): Point[] {
    return [[this.property("x")!.get() as number, this.property("y")!.get() as number]];
  }
}
QObject.install(PathElement);

export class PathLine extends PathElement {}
QObject.install(PathLine);

export class PathQuad extends PathElement {
  override points(from: Point): Point[] {
    const [end] = super.points(from), control: Point = [this.property("controlX")!.get() as number, this.property("controlY")!.get() as number];
    return Array.from({ length: 8 }, (_, index) => {
      const t = (index + 1) / 8, u = 1 - t;
      return [u * u * from[0] + 2 * u * t * control[0] + t * t * end[0], u * u * from[1] + 2 * u * t * control[1] + t * t * end[1]] as Point;
    });
  }
}
QObject.install(PathQuad);

export class PathAttribute extends QObject {
  static override readonly properties: typeof QObject.properties = { name: { type: "string" }, value: { type: "real" } };
}
QObject.install(PathAttribute);

export class PathPercent extends QObject {
  static override readonly properties: typeof QObject.properties = { value: { type: "real" } };
}
QObject.install(PathPercent);

/** A `Path` made of lines and quadratic curves, measured by length. */
export class Path extends QObject {
  static override readonly properties: typeof QObject.properties = { startX: { type: "real" }, startY: { type: "real" }, pathElements: { type: "list" }, closed: { type: "bool" } };

  override adopt(child: QObject) {
    this.property("pathElements")!.store([...this.property("pathElements")!.peek() as QObject[], child]);
    this.own(child);
  }

  private walk() {
    const points: Point[] = [[this.property("startX")!.get() as number, this.property("startY")!.get() as number]];
    const stops: Stop[] = [{ length: 0, attributes: new Map(), percent: null }];
    let length = 0;
    for (const element of this.property("pathElements")!.get() as QObject[]) {
      const stop = stops[stops.length - 1];
      if (element instanceof PathAttribute) stop.attributes.set(String(element.property("name")!.get()), element.property("value")!.get() as number);
      else if (element instanceof PathPercent) stop.percent = element.property("value")!.get() as number;
      if (!(element instanceof PathElement)) continue;
      for (const point of element.points(points[points.length - 1])) {
        const last = points[points.length - 1];
        length += Math.hypot(point[0] - last[0], point[1] - last[1]);
        points.push(point);
      }
      stops.push({ length, attributes: new Map(), percent: null });
    }
    return { points, stops, length };
  }

  attributeNames() {
    return [...new Set((this.property("pathElements")!.get() as QObject[]).filter(element => element instanceof PathAttribute).map(element => String(element.property("name")!.get())))];
  }

  private static interpolate(pairs: readonly (readonly [number, number])[], at: number) {
    if (!pairs.length) return at;
    let index = 0;
    while (index + 1 < pairs.length && pairs[index + 1][0] <= at) index++;
    const [x0, y0] = pairs[index], next = pairs[index + 1];
    if (!next || at <= x0) return y0;
    return y0 + (next[1] - y0) * (at - x0) / (next[0] - x0);
  }

  sample(fraction: number): Sample {
    const { points, stops, length } = this.walk(), total = length || 1;
    const percents = stops.filter(stop => stop.percent !== null).map(stop => [stop.percent!, stop.length / total] as const);
    const at = percents.length ? Path.interpolate([[0, 0], ...percents, ...(percents[percents.length - 1][0] < 1 ? [[1, 1] as const] : [])], fraction) : fraction;
    const attributes = new Map<string, number>();
    for (const name of new Set(stops.flatMap(stop => [...stop.attributes.keys()]))) {
      attributes.set(name, Path.interpolate(stops.filter(stop => stop.attributes.has(name)).map(stop => [stop.length / total, stop.attributes.get(name)!] as const), at));
    }
    return { point: this.locate(points, at * length), attributes };
  }

  private locate(points: readonly Point[], distance: number): Point {
    let remaining = distance;
    const lengths = points.slice(1).map((point, index) => Math.hypot(point[0] - points[index][0], point[1] - points[index][1]));
    for (const [index, length] of lengths.entries()) {
      if (remaining <= length && length > 0) {
        const t = remaining / length, [from, to] = [points[index], points[index + 1]];
        return [from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t];
      }
      remaining -= length;
    }
    return points[points.length - 1];
  }
}
QObject.install(Path);

/** QtQuick `PathView`: delegates spread along a path, with the current item held at the preferred highlight position. */
export class PathView extends ItemView {
  static override readonly properties: typeof QObject.properties = {
    path: { type: "var", value: null }, pathItemCount: { type: "int", value: -1 }, cacheItemCount: { type: "int" }, offset: { type: "real" },
    movementDirection: { type: "int" }, dragMargin: { type: "real" }, flickDeceleration: { type: "real", value: 100 },
    maximumFlickVelocity: { type: "real", value: 2500 }, highlightRangeMode: { type: "int", value: 2 }, highlightMoveDuration: { type: "int", value: 300 },
  };
  static override readonly enums: typeof QObject.enums = { Shortest: 0, Positive: 1, Negative: 2 };
  protected readonly attachedName = "PathView";
  private readonly position = new Cell(0);
  private readonly tween = new Tween(value => this.position.write(value));

  static attach(object: QObject) {
    return ViewAttached.find(object, "PathView");
  }

  protected moveTo(index: number, animate: boolean) {
    const count = this.count;
    if (!count || index < 0) return;
    const from = this.position.peek(), delta = ((index - from) % count + count * 1.5) % count - count / 2;
    this.tween.to(from, from + delta, animate ? this.property("highlightMoveDuration")!.peek() as number : 0);
  }

  private attributes = "";
  private sampled: Sample["attributes"] = new Map();

  protected layout() {
    const count = this.property("count")!.get() as number, path = this.property("path")!.get() as Path | null;
    this.property("delegate")!.get();
    if (!count || !(path instanceof Path)) return this.release(new Set());
    const attributes = path.attributeNames().join();
    if (attributes !== this.attributes) Cell.untracked(() => this.clear());
    this.attributes = attributes;
    const requested = this.property("pathItemCount")!.get() as number, slots = requested > 0 ? Math.min(requested, count) : count;
    const preferred = this.property("preferredHighlightBegin")!.get() as number, begin = preferred >= 0 && preferred <= 1 ? preferred : 0, position = ((this.position.read() % count) + count) % count;
    const keep = new Set<number>();
    for (let index = 0; index < count; index++) {
      const slot = ((begin * slots + index - position) % count + count) % count;
      if (slot >= slots) continue;
      keep.add(index);
      this.place(index, path.sample(slot / slots));
    }
    Cell.untracked(() => this.release(keep));
  }

  private place(index: number, { point: [x, y], attributes }: Sample) {
    this.sampled = attributes;
    const item = Cell.untracked(() => this.ensure(index)) as Item | null;
    if (!item) return;
    const attached = item.attachments.get("PathView") as ViewAttached;
    Cell.untracked(() => {
      attached.property("onPath")!.store(true);
      for (const [name, value] of attributes) attached.property(name)?.store(value);
    });
    const width = item.width, height = item.height, anchors = item.anchored ? item.anchors : null;
    Cell.untracked(() => {
      if (!anchors?.governs("x")) item.property("x")!.store(x - width / 2);
      if (!anchors?.governs("y")) item.property("y")!.store(y - height / 2);
    });
  }

  protected override configure(attached: ViewAttached) {
    const path = this.property("path")!.peek();
    if (!(path instanceof Path)) return;
    for (const name of path.attributeNames()) attached.declare(name, { type: "real" });
    for (const [name, value] of this.sampled) attached.property(name)?.store(value);
  }

  override incrementCurrentIndex() {
    this.step(1, true);
  }

  override decrementCurrentIndex() {
    this.step(-1, true);
  }

  override changed(name: string) {
    super.changed(name);
    if (name === "count" && this.completed) this.moveTo(this.currentIndex, false);
  }

  override componentComplete() {
    super.componentComplete();
    this.moveTo(this.currentIndex, false);
  }

  override destroy() {
    this.tween.stop();
    super.destroy();
  }
}
QObject.install(PathView);
