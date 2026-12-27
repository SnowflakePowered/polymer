import { Color } from "@polymer-fe/theme-shell/color";
import { ThemeFiles } from "../theme/files";
import type { PropertyValue } from "../theme/model";
import { Component, type Rect, type Screen } from "./component";
import { GlslEffect } from "./glsl";

type Texture = {
  source?: string; color: number; end: number; horizontal: boolean;
  fill?: string; position?: string; repeat?: string;
};

export class ImageInfo {
  private static sizes = new Map<string, Promise<readonly [number, number]>>();
  private static known = new Map<string, readonly [number, number]>();
  private static host: HTMLElement | null = null;

  static size(url: string) {
    return ImageInfo.known.get(url);
  }

  static load(url: string): Promise<readonly [number, number]> {
    let pending = ImageInfo.sizes.get(url);
    if (pending) return pending;
    pending = new Promise(resolve => {
      if (!ImageInfo.host) {
        ImageInfo.host = document.createElement("div");
        ImageInfo.host.style.cssText = "position:absolute;left:-10000px;top:0;width:1px;height:1px;overflow:hidden;opacity:0";
        document.body.appendChild(ImageInfo.host);
      }
      const image = document.createElement("img");
      const done = () => {
        const size = [image.naturalWidth, image.naturalHeight] as const;
        ImageInfo.known.set(url, size);
        image.remove();
        resolve(size);
      };
      image.addEventListener("load", done);
      image.addEventListener("error", done);
      image.setAttribute("src", url);
      ImageInfo.host.appendChild(image);
      if (image.complete && image.naturalWidth > 0) done();
    });
    ImageInfo.sizes.set(url, pending);
    return pending;
  }
}

export class ImageComponent extends Component {
  protected readonly tint: HTMLElement;
  protected readonly texture: HTMLElement;
  private url = "";
  private glsl: GlslEffect | null = null;

  constructor(screen: Screen, type: string, name: string) {
    super(screen, type, name);
    this.tint = document.createElement("div");
    this.texture = document.createElement("div");
    this.tint.style.cssText = "position:absolute;inset:0";
    this.texture.style.cssText = "position:absolute;inset:0";
    this.tint.appendChild(this.texture);
    this.node.appendChild(this.tint);
  }

  protected source() {
    return this.string("path") || this.string("default");
  }

  protected changed(name: string, _value: PropertyValue) {
    if (name !== "path" && name !== "default") return;
    const source = this.source();
    this.url = source && !/\{[a-z]+:/i.test(source) ? ThemeFiles.url(source) : "";
    if (this.url && !ImageInfo.size(this.url)) void ImageInfo.load(this.url).then(() => this.invalidate());
  }

  private natural(): readonly [number, number] | undefined {
    const size = this.url ? ImageInfo.size(this.url) : undefined;
    return size && size[0] > 0 && size[1] > 0 ? size : undefined;
  }

  protected measure(width: number | undefined, height: number | undefined, parent: Rect): [number | undefined, number | undefined] {
    const natural = this.natural();
    const [, , cw, ch] = parent;
    const maxSize = this.pair("maxSize");
    const minSize = this.pair("minSize");
    if (maxSize) {
      const [mw, mh] = [maxSize[0] * cw, maxSize[1] * ch];
      if (!natural) return [mw, mh];
      const scale = Math.min(mw / natural[0], mh / natural[1]);
      return [natural[0] * scale, natural[1] * scale];
    }
    if (minSize) return [minSize[0] * cw, minSize[1] * ch];
    if (width !== undefined && height !== undefined) {
      if (natural && width === 0 && height > 0) return [height * natural[0] / natural[1], height];
      if (natural && height === 0 && width > 0) return [width, width * natural[1] / natural[0]];
      return [width, height];
    }
    return natural ? [natural[0], natural[1]] : [0, 0];
  }

  protected get glslDrawn() {
    return this.glsl?.active ?? false;
  }

  private drawGlsl(color: number, colorEnd: number) {
    const program = this.url && !this.bool("tile", false) ? this.effects?.program() : null;
    if (!program) {
      this.glsl?.dispose();
      this.glsl = null;
      return false;
    }
    this.glsl ??= new GlslEffect(this.texture, () => this.invalidate());
    this.glsl.use(ThemeFiles.url(program.values.get("path")!));
    if (!this.glsl.active) return false;
    const parameters = new Map(program.values);
    this.state.forEach((value, key) => key.startsWith("shader.") && parameters.set(key.slice(7), String(value)));
    const horizontal = this.string("gradientType") === "horizontal";
    const radius = this.number("roundCorners", 0);
    this.glsl.image.setAttribute("src", this.url);
    this.glsl.image.style.objectFit = this.fill() === "cover" ? "cover" : "fill";
    this.glsl.draw({
      width: this.box.w, height: this.box.h,
      texture: this.natural() ?? [this.box.w, this.box.h], screen: [this.screen.width, this.screen.height],
      colors: [color, horizontal ? color : colorEnd, horizontal ? colorEnd : color, color],
      saturation: this.number("saturation", 1),
      cornerRadius: radius < 1 ? Math.max(this.box.w, this.box.h) * radius : radius,
      parameters,
    });
    return true;
  }

  private fill() {
    if (this.pair("minSize")) return "cover";
    if (this.bool("tile", false)) {
      const natural = this.natural();
      return natural ? `${natural[0]}px ${natural[1]}px` : "auto";
    }
    return "100% 100%";
  }

  static paintTexture(tint: CSSStyleDeclaration, texture: CSSStyleDeclaration, options: Texture) {
    const { source, color, end, horizontal, fill = "100% 100%", position = "center", repeat = "no-repeat" } = options;
    const url = source ? `url("${source}")` : "none";
    const plain = source !== undefined && Color.rgb(color) === 0xffffff && end === color;
    const gradient = horizontal ? "to right" : "to bottom";
    const multiply = !!source && !plain && Color.alpha(color) === Color.alpha(end);
    tint.opacity = plain || multiply ? String(Color.alpha(color)) : "1";
    const startColor = Color.css(multiply ? color | 0xff : color);
    const endColor = Color.css(multiply ? end | 0xff : end);
    tint.background = plain ? "" : end === color ? startColor : `linear-gradient(${gradient}, ${startColor}, ${endColor})`;
    tint.setProperty("mask-image", plain ? "none" : url);
    tint.setProperty("mask-size", fill);
    tint.setProperty("mask-repeat", repeat);
    tint.setProperty("mask-position", position);
    texture.backgroundImage = url;
    texture.backgroundSize = fill;
    texture.backgroundRepeat = repeat;
    texture.backgroundPosition = position;
    texture.setProperty("mix-blend-mode", multiply ? "multiply" : "normal");
    texture.display = plain || multiply ? "" : "none";
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    const [cx, cy] = this.pair("cropPos") ?? [0.5, 0.5];
    const color = this.number("color", 0xffffffff), end = this.number("colorEnd", color);
    const shaded = this.drawGlsl(color, end);
    const tint = this.tint.style, texture = this.texture.style;
    ImageComponent.paintTexture(tint, texture, {
      source: shaded ? "" : this.url, color: shaded ? 0xffffffff : color, end: shaded ? 0xffffffff : end,
      horizontal: this.string("gradientType") === "horizontal", fill: this.fill(),
      position: `${cx * 100}% ${cy * 100}%`, repeat: this.bool("tile", false) ? "repeat" : "no-repeat",
    });
    const radius = this.number("roundCorners", 0);
    tint.borderRadius = texture.borderRadius = radius ? `${radius < 1 ? radius * Math.min(this.box.w, this.box.h) : radius}px` : "";
    const flip = `scale(${this.bool("flipX", false) ? -1 : 1}, ${this.bool("flipY", false) ? -1 : 1})`;
    this.tint.style.transform = flip === "scale(1, 1)" ? "" : flip;
  }
}
