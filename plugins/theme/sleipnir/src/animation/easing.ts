import { QObject } from "../engine/object";

type Curve = (t: number) => number;

const BOUNCE: Curve = t => {
  const n = 7.5625, d = 2.75;
  if (t < 1 / d) return n * t * t;
  if (t < 2 / d) return n * (t -= 1.5 / d) * t + 0.75;
  if (t < 2.5 / d) return n * (t -= 2.25 / d) * t + 0.9375;
  return n * (t -= 2.625 / d) * t + 0.984375;
};

/** An `easing` group; `type` follows Qt's `Easing` enum order. */
export class Easing extends QObject {
  static override readonly properties: typeof QObject.properties = { type: { type: "int" }, amplitude: { type: "real", value: 1 }, overshoot: { type: "real", value: 1.70158 }, period: { type: "real", value: 0.3 }, bezierCurve: { type: "list" } };
  static override readonly enums: typeof QObject.enums = Object.fromEntries([
    ["Linear", 0],
    ...["Quad", "Cubic", "Quart", "Quint", "Sine", "Expo", "Circ", "Elastic", "Back", "Bounce"].flatMap((family, index) =>
      ["In", "Out", "InOut", "OutIn"].map((variant, offset) => [`${variant}${family}`, 1 + index * 4 + offset])),
  ]);

  private base(family: number): Curve {
    const overshoot = this.property("overshoot")!.peek() as number, period = this.property("period")!.peek() as number;
    const curves: Curve[] = [
      t => t * t, t => t ** 3, t => t ** 4, t => t ** 5, t => 1 - Math.cos(t * Math.PI / 2), t => t === 0 ? 0 : 2 ** (10 * (t - 1)),
      t => 1 - Math.sqrt(1 - t * t), t => t === 0 || t === 1 ? t : -(2 ** (10 * (t - 1))) * Math.sin((t - 1 - period / 4) * 2 * Math.PI / period),
      t => t * t * ((overshoot + 1) * t - overshoot), t => 1 - BOUNCE(1 - t),
    ];
    return curves[family];
  }

  curve(): Curve {
    const type = this.property("type")!.peek() as number;
    if (type <= 0 || type > 40) return t => t;
    const ease = this.base(Math.floor((type - 1) / 4)), out: Curve = t => 1 - ease(1 - t);
    return [ease, out, (t: number) => t < 0.5 ? ease(t * 2) / 2 : 0.5 + out(t * 2 - 1) / 2, (t: number) => t < 0.5 ? out(t * 2) / 2 : 0.5 + ease(t * 2 - 1) / 2][(type - 1) % 4];
  }
}
QObject.install(Easing);
