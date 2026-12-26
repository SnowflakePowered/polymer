import { span } from "../home/motion";

export type Point = readonly [number, number];

const WIDTH = 840, HEIGHT = 504, REST = 72, TURN = 487, TURNED = 0.69, SLANT = 0.967;
const LEAVING: Point = [-312, 821];

/** A LiveArea sheet with its top right corner turned over, creased halfway between that corner and where it now lies. */
export class Fold {
  static readonly height = HEIGHT;
  /** Where the corner lies while nobody touches it. */
  static readonly rest: Point = [REST * SLANT, REST];
  private static readonly corners: readonly Point[] = [[0, 0], [WIDTH, 0], [WIDTH, HEIGHT], [0, HEIGHT]];
  private readonly reach: number;
  /** The direction the corner was carried in. */
  private readonly along: Point;

  constructor(private readonly unit: number, [x, y]: Point) {
    this.reach = Math.hypot(x, y);
    this.along = [-x / this.reach, y / this.reach];
  }

  /** Where the corner is when a sheet closed without dragging it is turned over by `peeled`. */
  static path(peeled: number): Point {
    const turned = REST * (TURN / REST) ** Math.min(1, peeled / TURNED), left = Math.max(0, (peeled - TURNED) / (1 - TURNED));
    return [turned * SLANT + LEAVING[0] * left, turned + LEAVING[1] * left];
  }

  /** How much of what stands on the sheet still shows. */
  get shown() { return 1 - span(this.reach, 286, 962); }

  /** How far a point lies from the crease, away from the corner. */
  private distance([x, y]: Point) { return (x - WIDTH) * this.along[0] + y * this.along[1] - this.reach / 2; }

  /** The part of the sheet on one side of the crease. */
  private side(sign: 1 | -1) {
    const points = Fold.corners.flatMap((from, index) => {
      const to = Fold.corners[(index + 1) % 4], a = sign * this.distance(from), b = sign * this.distance(to);
      const crossing: Point[] = a * b < 0 ? [[from[0] + (to[0] - from[0]) * a / (a - b), from[1] + (to[1] - from[1]) * a / (a - b)]] : [];
      return a >= 0 ? [from, ...crossing] : crossing;
    });
    return points.length < 3 ? "polygon(0px 0px, 0px 0px, 0px 0px)" : `polygon(${points.map(([x, y]) => `${(x * this.unit).toFixed(1)}px ${(y * this.unit).toFixed(1)}px`).join(", ")})`;
  }

  get sheet() { return this.side(1); }

  /** The turned corner, before `mirror` lays it over the sheet. */
  get flap() { return this.side(-1); }

  get mirror() {
    const [x, y] = this.along, shift = -2 * this.distance([0, 0]) * this.unit;
    return `matrix(${[1 - 2 * x * x, -2 * x * y, -2 * x * y, 1 - 2 * y * y, shift * x, shift * y].map(value => value.toFixed(5)).join(", ")})`;
  }

  /** A gradient running from the sheet to its corner, with stops placed from the crease. */
  private gradient(stops: readonly (readonly [string, number])[]) {
    const [x, y] = this.along, crease = WIDTH * -x + HEIGHT * y - this.reach / 2;
    return `linear-gradient(${(Math.atan2(-x, y) * 180 / Math.PI).toFixed(2)}deg, ${stops.map(([color, offset]) => `${color} ${((crease + offset) * this.unit).toFixed(1)}px`).join(", ")})`;
  }

  /** The light on the back of the turned corner. */
  get light() {
    const tip = this.reach / 2;
    return this.gradient([["rgba(255, 255, 255, .16)", 0], ["rgba(255, 255, 255, .3)", tip * 0.08], ["rgba(255, 255, 255, .17)", tip * 0.4], ["rgba(255, 255, 255, 0)", tip * 0.68], ["rgba(0, 0, 0, .14)", tip]]);
  }

  /** The shadow the turned corner casts on the sheet. */
  get shadow() {
    const depth = 0.36 * Math.min(1, this.reach / 450);
    return this.gradient([["rgba(0, 0, 0, 0)", -240], [`rgba(0, 0, 0, ${(depth * 0.45).toFixed(3)})`, -100], [`rgba(0, 0, 0, ${depth.toFixed(3)})`, 0]]);
  }
}
