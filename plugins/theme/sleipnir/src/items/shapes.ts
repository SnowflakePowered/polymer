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

  css() {
    const stops = (this.property("stops")!.get() as GradientStop[]).map(stop => `${Color.css(stop.property("color")!.get())} ${(stop.property("position")!.get() as number) * 100}%`);
    return `linear-gradient(${this.property("orientation")!.get() === 1 ? "to right" : "to bottom"}, ${stops.join(", ")})`;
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
    const start = this.property("start")!.get() as { x: number; y: number }, end = this.property("end")!.get() as { x: number; y: number } | null ?? { x: 0, y: this.height };
    const angle = Math.atan2(end.x - start.x, start.y - end.y) * 180 / Math.PI;
    this.background = gradient instanceof Gradient ? gradient.css().replace(/^linear-gradient\([^,]*,/, `linear-gradient(${angle}deg,`) : "";
    this.repaint();
  }, "gradient");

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
    this.css("background", this.background || Color.css(this.value("color")));
    this.css("border-radius", `${this.value<number>("radius")}px`);
    this.css("box-sizing", "border-box");
    this.css("border", border && width > 0 && color !== "transparent" ? `${width}px solid ${color}` : "none");
  }

  override destroy() {
    this.gradientEffect?.dispose();
    super.destroy();
  }
}
QObject.install(Rectangle);

/** `Column` and `Row`: stack visible children with `spacing` between them. */
export class Positioner extends Item {
  static override readonly properties: typeof QObject.properties = {
    spacing: { type: "real" }, padding: { type: "real" }, leftPadding: { type: "real" }, rightPadding: { type: "real" }, topPadding: { type: "real" }, bottomPadding: { type: "real" },
  };
  protected readonly vertical: boolean = true;
  private layout = new Effect(() => this.arrange(), "positioner", true);

  constructor() {
    super();
    for (const side of ["left", "right", "top", "bottom"]) this.property(`${side}Padding`)!.bind(() => this.property("padding")!.get(), "padding");
  }

  override componentComplete() {
    super.componentComplete();
    this.layout.evaluate();
  }

  private arrange() {
    const spacing = this.property("spacing")!.get() as number, vertical = this.vertical;
    const [start, end, side, otherSide] = (vertical ? ["top", "bottom", "left", "right"] : ["left", "right", "top", "bottom"]).map(name => this.property(`${name}Padding`)!.get() as number);
    let offset = start, breadth = 0, count = 0;
    for (const child of this.property("children")!.get() as Item[]) {
      if (!child.visible || !child.width || !child.height) continue;
      const along = vertical ? child.height : child.width, across = vertical ? child.width : child.height;
      Cell.untracked(() => {
        child.property(vertical ? "y" : "x")!.store(offset);
        if (side) child.property(vertical ? "x" : "y")!.store(side);
      });
      offset += along + spacing;
      breadth = Math.max(breadth, across);
      count++;
    }
    const length = Math.max(start + end, offset - (count ? spacing : 0) + end);
    Cell.untracked(() => {
      this.property(vertical ? "implicitHeight" : "implicitWidth")!.store(length);
      this.property(vertical ? "implicitWidth" : "implicitHeight")!.store(breadth + side + otherSide);
    });
  }

  override destroy() {
    this.layout.dispose();
    super.destroy();
  }
}
QObject.install(Positioner);

export class Column extends Positioner {}
QObject.install(Column);

export class Row extends Positioner {
  protected override readonly vertical = false;
}
QObject.install(Row);
