import { Color } from "../engine/color";
import { QObject } from "../engine/object";
import { Cell, Effect } from "../engine/reactive";
import { Image } from "./image";
import { Item } from "./item";
import type { Paint } from "./layer";
import { Mirror } from "./mirror";
import { Gradient, Rectangle } from "./shapes";

const SIZES = ["100% 100%", "contain", "cover", "auto", "auto", "auto", "auto"];

/** A QtGraphicalEffects item. Effects redraw an `Image` or `Rectangle` source with CSS backgrounds, masks and filters. */
export class GraphicalEffect extends Item {
  static override readonly properties: typeof QObject.properties = { source: { type: "var", value: null }, cached: { type: "bool" } };
  private painted: Paint = {};
  protected layerHost: Item | null = null;
  private readonly mirror = new Mirror(this.node);
  private effect = new Effect(() => {
    const source = this.item(), mirrored = this.mirrored(source);
    this.mirror.follow(mirrored ? source : null, true, this.property("width")!.get() as number, this.property("height")!.get() as number);
    const { filter, ...rest } = this.render();
    this.mirror.filter(mirrored && filter || "none");
    Cell.untracked(() => {
      this.painted = mirrored ? rest : filter ? { ...rest, filter } : rest;
      this.repaint();
      this.layerHost?.repaint();
    });
  }, "graphical effect");

  attachLayer(host: Item | null) {
    this.layerHost = host;
    this.property("source")!.store(host);
  }

  layerPaint(): Paint {
    return Object.fromEntries(Object.entries(this.painted).filter(([name]) => !name.startsWith("background")));
  }

  protected render(): Paint {
    return {};
  }

  protected mirrored(item: Item | null): item is Item {
    const plain = item instanceof Image || item instanceof Rectangle && !(item.property("children")!.get() as Item[]).length;
    return !!item && !this.layerHost && !plain && !item.node.contains(this.node);
  }

  protected item(name = "source") {
    const value = this.property(name)!.get();
    return value instanceof Item ? value : null;
  }

  protected layers(item: Item | null, prefix: "background" | "mask"): Paint {
    if (item instanceof Image) {
      const url = item.property("source")!.get() as string, mode = item.property("fillMode")!.get() as number;
      return url ? { [`${prefix}-image`]: `url("${url}")`, [`${prefix}-size`]: SIZES[mode] ?? "100% 100%", [`${prefix}-position`]: "center", [`${prefix}-repeat`]: "no-repeat" } : {};
    }
    if (item instanceof Rectangle && !(prefix === "background" && this.mirrored(item))) {
      const gradient = item.property("gradient")!.get(), radius = `${item.property("radius")!.get()}px`;
      if (prefix === "mask") return { "border-radius": radius, "mask-image": this.rectangleMask(item) };
      return gradient instanceof Gradient ? { background: gradient.css(), "border-radius": radius } : { "background-color": Color.css(item.property("color")!.get()), "border-radius": radius };
    }
    if (prefix !== "mask" || !item) return {};
    const layers: [string, string, string][] = [];
    this.masks(item, 0, 0, layers);
    if (!layers.length) return {};
    return { "mask-image": layers.map(layer => layer[0]).join(", "), "mask-position": layers.map(layer => layer[1]).join(", "), "mask-size": layers.map(layer => layer[2]).join(", "), "mask-repeat": "no-repeat" };
  }

  private rectangleMask(item: Rectangle) {
    const gradient = item.property("gradient")!.get();
    if (gradient instanceof Gradient) return gradient.css();
    const color = Color.css(item.property("color")!.get());
    return `linear-gradient(${color}, ${color})`;
  }

  private masks(parent: Item, x: number, y: number, layers: [string, string, string][]) {
    for (const child of parent.property("children")!.get() as Item[]) {
      const left = x + child.x, top = y + child.y, url = child instanceof Image ? child.property("source")!.get() as string : "";
      if (child instanceof Rectangle) {
        layers.push([this.rectangleMask(child), `${left}px ${top}px`, `${child.width}px ${child.height}px`]);
      } else if (url) {
        const width = child.property("paintedWidth")!.get() as number || child.width, height = child.property("paintedHeight")!.get() as number || child.height;
        layers.push([`url("${url}")`, `${left + (child.width - width) / 2}px ${top + (child.height - height) / 2}px`, `${width}px ${height}px`]);
      }
      this.masks(child, left, top, layers);
    }
  }

  protected tint(name: string) {
    return Color.css(this.property(name)!.get());
  }

  protected override decorations(): Paint {
    return this.layerHost ? super.decorations() : { ...super.decorations(), ...this.painted };
  }

  override componentComplete() {
    super.componentComplete();
    this.effect.evaluate();
  }

  override destroy() {
    this.effect.dispose();
    this.mirror.dispose();
    super.destroy();
  }
}
QObject.install(GraphicalEffect);

export class ColorOverlay extends GraphicalEffect {
  static override readonly properties: typeof QObject.properties = { color: { type: "color", value: "transparent" } };

  protected override render() {
    const source = this.item();
    if (source instanceof Image && source.property("status")!.get() !== 1) return {};
    const mask = source instanceof Image ? this.layers(source, "mask") : {};
    return { ...mask, "background-color": this.tint("color"), "border-radius": source instanceof Rectangle ? `${source.property("radius")!.get()}px` : "0px" };
  }
}
QObject.install(ColorOverlay);

export class OpacityMask extends GraphicalEffect {
  static override readonly properties: typeof QObject.properties = { maskSource: { type: "var", value: null }, invert: { type: "bool" } };

  private inverted(frame: Paint): Paint {
    if (!frame["mask-image"]) return {};
    const radius = Number.parseFloat(frame["border-radius"]);
    const positions = frame["mask-position"] ?? "center", sizes = frame["mask-size"] ?? "100% 100%";
    const layers = positions.split(",").length;
    const shape = radius > 0 ? `url("data:image/svg+xml,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg"><rect width="100%" height="100%" rx="${radius}"/></svg>`)}"), ` : "";
    return {
      "mask-image": `linear-gradient(black, black), ${shape}${frame["mask-image"]}`,
      "mask-size": "100% 100%, ".repeat(shape ? 2 : 1) + sizes,
      "mask-position": "center, ".repeat(shape ? 2 : 1) + positions,
      "mask-repeat": "no-repeat",
      "mask-composite": (shape ? "subtract, intersect" : "subtract") + ", add".repeat(layers),
    };
  }

  protected override render() {
    const mask = this.item("maskSource");
    const frame = mask instanceof BorderImage ? mask.frame() : this.layers(mask, "mask");
    const clip: Paint = this.layerHost && mask instanceof Rectangle ? { overflow: "hidden" } : {};
    const paint = this.property("invert")!.get() ? this.inverted(frame) : frame;
    return { ...this.layers(this.item(), "background"), ...paint, ...clip };
  }
}
QObject.install(OpacityMask);

export class DropShadow extends GraphicalEffect {
  static override readonly properties: typeof QObject.properties = {
    horizontalOffset: { type: "real" }, verticalOffset: { type: "real" }, radius: { type: "real", value: 4 }, samples: { type: "int", value: 9 }, fast: { type: "bool" },
    color: { type: "color", value: "#000000" }, spread: { type: "real" }, transparentBorder: { type: "bool", value: true },
  };

  protected override render() {
    const source = this.item(), x = this.property("horizontalOffset")!.get(), y = this.property("verticalOffset")!.get();
    const radius = this.property("radius")!.get() as number, color = this.tint("color");
    if (source instanceof Image || this.layerHost || this.mirrored(source)) return { ...this.layers(source, "background"), filter: `drop-shadow(${x}px ${y}px ${radius / 2}px ${color})` };
    return { ...this.layers(source, "background"), "box-shadow": `${x}px ${y}px ${radius}px ${(this.property("spread")!.get() as number) * radius}px ${color}` };
  }
}
QObject.install(DropShadow);

export class Glow extends DropShadow {
  static override readonly properties: typeof QObject.properties = { radius: { type: "real", value: 4 }, cornerRadius: { type: "real" } };
}
QObject.install(Glow);

export class RectangularGlow extends GraphicalEffect {
  static override readonly properties: typeof QObject.properties = { glowRadius: { type: "real" }, spread: { type: "real" }, color: { type: "color", value: "#ffffff" }, cornerRadius: { type: "real" } };

  protected override render() {
    const radius = this.property("glowRadius")!.get() as number;
    return { "box-shadow": `0 0 ${radius}px ${(this.property("spread")!.get() as number) * radius}px ${this.tint("color")}`, "border-radius": `${this.property("cornerRadius")!.get()}px` };
  }
}
QObject.install(RectangularGlow);

export class FastBlur extends GraphicalEffect {
  static override readonly properties: typeof QObject.properties = { radius: { type: "real" }, transparentBorder: { type: "bool" } };

  protected override render() {
    return { ...this.layers(this.item(), "background"), filter: `blur(${(this.property("radius")!.get() as number) / 2}px)` };
  }
}
QObject.install(FastBlur);

export class GaussianBlur extends FastBlur {
  static override readonly properties: typeof QObject.properties = { samples: { type: "int", value: 9 }, deviation: { type: "real" } };
}
QObject.install(GaussianBlur);

export class RecursiveBlur extends FastBlur {
  static override readonly properties: typeof QObject.properties = { loops: { type: "int" }, progress: { type: "real", value: 1 } };

  protected override render() {
    const radius = (this.property("radius")!.get() as number) / 2 * Math.sqrt(Math.max(1, this.property("loops")!.get() as number));
    return { ...this.layers(this.item(), "background"), filter: `blur(${radius}px)` };
  }
}
QObject.install(RecursiveBlur);

export class Desaturate extends GraphicalEffect {
  static override readonly properties: typeof QObject.properties = { desaturation: { type: "real" } };

  protected override render() {
    return { ...this.layers(this.item(), "background"), filter: `grayscale(${this.property("desaturation")!.get()})` };
  }
}
QObject.install(Desaturate);

export class BrightnessContrast extends GraphicalEffect {
  static override readonly properties: typeof QObject.properties = { brightness: { type: "real" }, contrast: { type: "real" } };

  protected override render() {
    const brightness = 1 + (this.property("brightness")!.get() as number), contrast = 1 + (this.property("contrast")!.get() as number);
    return { ...this.layers(this.item(), "background"), filter: `brightness(${brightness}) contrast(${contrast})` };
  }
}
QObject.install(BrightnessContrast);

const BLENDS: Readonly<Record<string, string>> = {
  multiply: "multiply", screen: "screen", overlay: "overlay", darken: "darken", lighten: "lighten", darkerColor: "darken", lighterColor: "lighten",
  colorDodge: "color-dodge", colorBurn: "color-burn", hardLight: "hard-light", softLight: "soft-light", difference: "difference", exclusion: "exclusion",
  hue: "hue", saturation: "saturation", color: "color", luminosity: "luminosity", addition: "plus-lighter",
};

/** QtGraphicalEffects `Blend`: `foregroundSource` drawn over `source` with a CSS blend mode. */
export class Blend extends GraphicalEffect {
  static override readonly properties: typeof QObject.properties = { foregroundSource: { type: "var", value: null }, mode: { type: "string", value: "normal" } };
  private readonly foreground = new Mirror(this.node);

  protected override render() {
    this.foreground.follow(this.item("foregroundSource"), true, this.property("width")!.get() as number, this.property("height")!.get() as number);
    this.foreground.blend(BLENDS[this.property("mode")!.get() as string] ?? "normal");
    return { ...this.layers(this.item(), "background"), isolation: "isolate" };
  }

  override destroy() {
    this.foreground.dispose();
    super.destroy();
  }
}
QObject.install(Blend);

/** QtQuick `BorderImage`, painted as a stretched image; as an `OpacityMask` source it masks to its border frame. */
export class BorderImage extends Image {
  static override readonly properties: typeof QObject.properties = { horizontalTileMode: { type: "int" }, verticalTileMode: { type: "int" } };
  static override readonly methods: typeof QObject.methods = ["border"];
  static override readonly enums: typeof QObject.enums = { Stretch: 0, Repeat: 1, Round: 2 };
  readonly border = new BorderGroup();

  frame(): Paint {
    const [left, right, top, bottom] = (["left", "right", "top", "bottom"] as const).map(side => this.border.property(side)!.get() as number);
    const strip = "linear-gradient(#000, #000)";
    return {
      "mask-image": [strip, strip, strip, strip].join(", "),
      "mask-size": `100% ${top}px, 100% ${bottom}px, ${left}px 100%, ${right}px 100%`,
      "mask-position": "top, bottom, left, right",
      "mask-repeat": "no-repeat",
    };
  }
}
QObject.install(BorderImage);

export class BorderGroup extends QObject {
  static override readonly properties: typeof QObject.properties = { left: { type: "int" }, right: { type: "int" }, top: { type: "int" }, bottom: { type: "int" } };
}
QObject.install(BorderGroup);
