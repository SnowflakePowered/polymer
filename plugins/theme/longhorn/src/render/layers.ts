import { ThemeFiles } from "../theme/files";
import type { ThemeElement } from "../theme/model";
import { Component } from "./component";
import { GlslEffect, ShaderCapture, type GlslFrame } from "./glsl";

export class ScreenShader extends Component {
  private readonly capture = new ShaderCapture();
  private readonly original = new GlslEffect(this.node, () => this.parent?.invalidate());
  private readonly filtered = new GlslEffect(this.node, () => this.parent?.invalidate());

  applyTheme(element: ThemeElement) {
    super.applyTheme(element);
    if (!element.has("size")) this.set("size", [1, 1]);
    const path = this.string("path");
    if (!path) return;
    this.original.use("identity");
    this.filtered.use(ThemeFiles.url(path));
  }

  protected changed(name: string) {
    if (name === "visible") this.parent?.invalidate();
  }

  backdrop(layers: HTMLElement[]) {
    const active = this.filtered.active && this.original.active && this.bool("visible", true);
    if (!active) return false;
    const capture = this.capture.node;
    this.capture.size(this.screen.width, this.screen.height);
    if (layers.some((node, index) => capture.children[index] !== node)) capture.append(...layers);
    return true;
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    if (!this.filtered.active || !this.original.active) {
      this.node.style.display = "none";
      return;
    }
    const { width, height } = this.screen;
    const { x, y, w, h } = this.box;
    Object.assign(this.node.style, { left: "0", top: "0", width: `${width}px`, height: `${height}px` });
    const parameters = new Map<string, string>();
    this.state.forEach((value, key) => parameters.set(key, String(value)));
    const frame: GlslFrame = {
      width, height, screen: [width, height], texture: [width, height], saturation: 1, cornerRadius: 0,
      colors: [0xffffffff, 0xffffffff, 0xffffffff, 0xffffffff], parameters,
    };
    const partial = x > 0 || y > 0 || w + x < width || h + y < height;
    this.original.image.style.display = partial ? "" : "none";
    if (partial) this.original.draw(frame, this.capture.node);
    this.filtered.image.style.clipPath = partial ? `inset(${y}px ${width - x - w}px ${height - y - h}px ${x}px)` : "";
    this.filtered.draw(frame, this.capture.node);
  }

  stop(restore: boolean) {
    this.filtered.dispose();
    this.original.dispose();
    this.capture.dispose();
    super.stop(restore);
  }
}

export class ViewRoot extends Component {
  protected arrange(ordered: Component[]) {
    const layers: HTMLElement[] = [];
    for (const child of ordered) {
      if (child instanceof ScreenShader && child.backdrop(layers)) layers.length = 0;
      layers.push(child.node);
    }
    if (layers.some((node, index) => this.node.children[index] !== node)) this.node.append(...layers);
  }
}
