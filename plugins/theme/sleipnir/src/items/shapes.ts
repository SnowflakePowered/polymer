import { Color } from "../engine/color";
import { QObject } from "../engine/object";
import { Cell, Effect } from "../engine/reactive";
import { Item } from "./item";

/** A `Gradient` with its `GradientStop`s, drawn top to bottom unless `orientation` is horizontal. */
export class Gradient extends QObject {
  static override readonly properties: typeof QObject.properties = { stops: { type: "list" }, orientation: { type: "int", value: 2 } };
  static override readonly enums: typeof QObject.enums = { Horizontal: 1, Vertical: 2 };

  override adopt(child: QObject) {
    if (child instanceof GradientStop) this.property("stops")!.set([...this.property("stops")!.peek() as GradientStop[], child]);
    else super.adopt(child);
  }

  colors() {
    return (this.property("stops")!.get() as GradientStop[]).map(stop => `${Color.css(stop.property("color")!.get())} ${(stop.property("position")!.get() as number) * 100}%`).join(", ");
  }

  css() {
    return `linear-gradient(${this.property("orientation")!.get() === 1 ? "to right" : "to bottom"}, ${this.colors()})`;
  }
}
QObject.install(Gradient);

export class LinearGradient extends Item {
  static override readonly properties: typeof QObject.properties = {
    start: { type: "var", value: { x: 0, y: 0 } }, end: { type: "var", value: null }, gradient: { type: "var", value: null }, source: { type: "var", value: null }, cached: { type: "bool" },
  };
  private background = "";
  private gradientEffect = new Effect(() => {
    const gradient = this.property("gradient")!.get();
    this.background = gradient instanceof Gradient ? this.shade(gradient) : "";
    this.repaint();
  }, "gradient");

  protected shade(gradient: Gradient) {
    const start = this.property("start")!.get() as { x: number; y: number }, end = this.property("end")!.get() as { x: number; y: number } | null ?? { x: 0, y: this.height };
    return `linear-gradient(${Math.atan2(end.x - start.x, start.y - end.y) * 180 / Math.PI}deg, ${gradient.colors()})`;
  }

  protected centre() {
    return `${this.width / 2 + (this.property("horizontalOffset")!.get() as number)}px ${this.height / 2 + (this.property("verticalOffset")!.get() as number)}px`;
  }

  protected override paint() {
    super.paint();
    this.css("background", this.background);
  }

  override componentComplete() {
    super.componentComplete();
    this.gradientEffect.evaluate();
  }

  override destroy() {
    this.gradientEffect.dispose();
    super.destroy();
  }
}
QObject.install(LinearGradient);

/** QtGraphicalEffects `RadialGradient`: an ellipse of `gradient` around the offset centre. */
export class RadialGradient extends LinearGradient {
  static override readonly properties: typeof QObject.properties = {
    horizontalOffset: { type: "real" }, verticalOffset: { type: "real" }, horizontalRadius: { type: "real", value: 50 }, verticalRadius: { type: "real", value: 50 }, angle: { type: "real" },
  };

  protected override shade(gradient: Gradient) {
    return `radial-gradient(${this.property("horizontalRadius")!.get()}px ${this.property("verticalRadius")!.get()}px at ${this.centre()}, ${gradient.colors()})`;
  }
}
QObject.install(RadialGradient);

/** QtGraphicalEffects `ConicalGradient`: `gradient` swept around the offset centre from `angle`. */
export class ConicalGradient extends LinearGradient {
  static override readonly properties: typeof QObject.properties = { horizontalOffset: { type: "real" }, verticalOffset: { type: "real" }, angle: { type: "real" } };

  protected override shade(gradient: Gradient) {
    return `conic-gradient(from ${this.property("angle")!.get()}deg at ${this.centre()}, ${gradient.colors()})`;
  }
}
QObject.install(ConicalGradient);

export class GradientStop extends QObject {
  static override readonly properties: typeof QObject.properties = { position: { type: "real" }, color: { type: "color" } };
}
QObject.install(GradientStop);

export class Border extends QObject {
  static override readonly properties: typeof QObject.properties = { width: { type: "real", value: 1 }, color: { type: "color" }, pixelAligned: { type: "bool", value: true } };

  constructor(private owner: Item) {
    super();
  }

  override changed(name: string) {
    super.changed(name);
    this.owner.repaint();
  }
}
QObject.install(Border);

export class Rectangle extends Item {
  static override readonly properties: typeof QObject.properties = { color: { type: "color", value: "#ffffff" }, radius: { type: "real" }, gradient: { type: "var", value: null } };
  static override readonly methods: typeof QObject.methods = ["border"];
  private borderGroup: Border | null = null;
  private gradientEffect: Effect | null = null;
  private background = "";

  get border() {
    return this.borderGroup ??= new Border(this);
  }

  override changed(name: string) {
    super.changed(name);
    if (name !== "gradient") return;
    this.gradientEffect?.dispose();
    const gradient = this.property("gradient")!.peek();
    this.gradientEffect = gradient instanceof Gradient ? new Effect(() => { this.background = gradient.css(); this.repaint(); }, "gradient") : null;
    this.background = "";
    this.gradientEffect?.evaluate();
  }

  protected override paint() {
    super.paint();
    const border = this.borderGroup, width = border ? border.property("width")!.peek() as number : 0, color = border ? Color.css(border.property("color")!.peek()) : "";
    this.css("background", this.background || Color.css(this.read("color")));
    this.css("border-radius", `${this.read<number>("radius")}px`);
    this.css("box-sizing", "border-box");
    this.css("border", border && width > 0 && color !== "transparent" ? `${width}px solid ${color}` : "none");
  }

  override destroy() {
    this.gradientEffect?.dispose();
    super.destroy();
  }
}
QObject.install(Rectangle);
