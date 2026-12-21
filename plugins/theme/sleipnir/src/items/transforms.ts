import { QObject } from "../engine/object";
import type { Item } from "./item";

const REAL = { type: "real" } as const;
type Matrix = Readonly<Record<string, number>>;

/** The base of the `transform` list types; repaints every item that lists it whenever one of its values changes. */
export class Transform extends QObject {
  readonly owners = new Set<Item>();

  override changed(name: string) {
    super.changed(name);
    for (const owner of this.owners) owner.repaint();
  }

  protected group(name: string) {
    return this.property(name)!.peek() as TransformVector;
  }

  protected around(origin: TransformVector, css: string) {
    const x = origin.property("x")!.peek(), y = origin.property("y")!.peek();
    return `translate(${x}px, ${y}px) ${css} translate(${-Number(x)}px, ${-Number(y)}px)`;
  }

  css() {
    return "";
  }
}
QObject.install(Transform);

/** The `origin` and `axis` groups of a transform. */
export class TransformVector extends QObject {
  static override readonly properties: typeof QObject.properties = { x: REAL, y: REAL, z: REAL };

  constructor(private readonly owner: Transform) {
    super();
  }

  override changed(name: string) {
    super.changed(name);
    this.owner.changed("origin");
  }
}
QObject.install(TransformVector);

export class Translate extends Transform {
  static override readonly properties: typeof QObject.properties = { x: REAL, y: REAL };

  override css() {
    return `translate(${this.property("x")!.peek()}px, ${this.property("y")!.peek()}px)`;
  }
}
QObject.install(Translate);

export class Scale extends Transform {
  static override readonly properties: typeof QObject.properties = { xScale: { type: "real", value: 1 }, yScale: { type: "real", value: 1 }, origin: { type: "var" } };

  constructor() {
    super();
    this.property("origin")!.store(new TransformVector(this));
  }

  override css() {
    return this.around(this.group("origin"), `scale(${this.property("xScale")!.peek()}, ${this.property("yScale")!.peek()})`);
  }
}
QObject.install(Scale);

export class Rotation extends Transform {
  static override readonly properties: typeof QObject.properties = { angle: REAL, origin: { type: "var" }, axis: { type: "var" } };

  constructor() {
    super();
    this.property("origin")!.store(new TransformVector(this));
    const axis = new TransformVector(this);
    axis.property("z")!.store(1);
    this.property("axis")!.store(axis);
  }

  override css() {
    const [x, y, z] = ["x", "y", "z"].map(name => this.group("axis").property(name)!.peek() as number), angle = this.property("angle")!.peek();
    return this.around(this.group("origin"), !x && !y ? `rotate(${angle}deg)` : `rotate3d(${x}, ${y}, ${z}, ${angle}deg)`);
  }
}
QObject.install(Rotation);

/** QtQuick `Matrix4x4`: an arbitrary matrix from `Qt.matrix4x4`, drawn as a 2D matrix when it has no depth. */
export class Matrix4x4 extends Transform {
  static override readonly properties: typeof QObject.properties = { matrix: { type: "var" } };

  override css() {
    const matrix = this.property("matrix")!.peek() as Matrix | undefined;
    if (!matrix) return "";
    const m = (row: number, column: number) => Number(matrix[`m${row}${column}`] ?? (row === column ? 1 : 0));
    const flat = [m(1, 3), m(2, 3), m(3, 1), m(3, 2), m(3, 4), m(4, 3), m(4, 1), m(4, 2), m(3, 3) - 1, m(4, 4) - 1].every(value => value === 0);
    if (flat) return `matrix(${m(1, 1)}, ${m(2, 1)}, ${m(1, 2)}, ${m(2, 2)}, ${m(1, 4)}, ${m(2, 4)})`;
    return `matrix3d(${[1, 2, 3, 4].flatMap(column => [1, 2, 3, 4].map(row => m(row, column))).join(", ")})`;
  }
}
QObject.install(Matrix4x4);
