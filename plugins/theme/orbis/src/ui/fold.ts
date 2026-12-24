type Point = readonly [number, number];

const WIDTH = 840, HEIGHT = 504, REST = 52;

/** The crease of a LiveArea sheet peeled from its top right corner towards its bottom left. */
export class Fold {
  private static readonly corners: readonly Point[] = [[0, 0], [WIDTH, 0], [WIDTH, HEIGHT], [0, HEIGHT]];
  private readonly depth: number;

  constructor(private readonly unit: number, peeled: number) {
    this.depth = REST + peeled * (WIDTH + HEIGHT - REST);
  }

  /** How far a drag of `travel` screen pixels away from the corner peels the sheet. */
  progress(travel: number) {
    return Math.max(0, Math.min(1, travel / 2 / this.unit / (WIDTH + HEIGHT - REST)));
  }

  /** The part of the sheet on one side of the crease. */
  private side(sign: 1 | -1): Point[] {
    const distance = ([x, y]: Point) => sign * (WIDTH - x + y - this.depth);
    return Fold.corners.flatMap((from, index) => {
      const to = Fold.corners[(index + 1) % 4], a = distance(from), b = distance(to);
      const crossing: Point[] = a * b < 0 ? [[from[0] + (to[0] - from[0]) * a / (a - b), from[1] + (to[1] - from[1]) * a / (a - b)]] : [];
      return a >= 0 ? [from, ...crossing] : crossing;
    });
  }

  private polygon(points: readonly Point[]) {
    return points.length < 3 ? "polygon(0px 0px, 0px 0px, 0px 0px)" : `polygon(${points.map(([x, y]) => `${(x * this.unit).toFixed(1)}px ${(y * this.unit).toFixed(1)}px`).join(", ")})`;
  }

  get sheet() { return this.polygon(this.side(1)); }

  /** The turned-over corner, mirrored across the crease in the fold layer's own space. */
  get flap() {
    return this.polygon(this.side(-1).map(([x, y]) => [WIDTH - this.depth + y + HEIGHT, this.depth - WIDTH + x] as const));
  }

  get shade() {
    const at = (offset: number) => `${((this.depth / Math.SQRT2 + offset) * this.unit).toFixed(1)}px`;
    const curl = Math.min(90, this.depth * 0.7);
    return `linear-gradient(225deg, #5a6b80 ${at(0)}, #c9d6e4 ${at(curl * 0.25)}, #ffffff ${at(curl * 0.5)}, #b4c3d6 ${at(curl)}, #8fa2ba ${at(curl * 3)})`;
  }
}
