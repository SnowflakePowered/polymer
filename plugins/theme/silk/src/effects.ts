import type { GlslShader } from "@polymer-fe/frontend/types/glsl";
import type { Layout } from "./layout";
import type { Cocoon } from "./theme";
import surface from "./surface.wgsl?raw";
import focus from "./focus.wgsl?raw";
import glass from "./glass.wgsl?raw";

export class Effects {
  suspended = false;
  private capture?: HTMLElement;
  private wallpapers: HTMLImageElement[] = [];
  private ring = document.createElement("img");
  private cursor?: GlslShader;
  private material?: GlslShader;
  private timer?: number;
  private roundness: number;
  private thickness: number;

  constructor(private theme: Cocoon, private host: HTMLElement, paper: HTMLElement) {
    this.roundness = theme.number("icon_roundness", 4 / 23, 0, 0.5);
    this.thickness = Math.round(theme.number("highlight_thickness", 1, 0.5) * 20) / 20;
    const hero = document.createElement("img");
    hero.className = "wallpaper hero-paper";
    this.wallpapers.push(hero);
    paper.append(hero);
    if (!window.Polymer?.glsl || !this.ring.attachShader) return;
    paper.parentElement!.append(this.ring);
    const cursor = this.cursor = this.attach(this.ring, "focus", focus);
    const style = host.getAttribute("data-cursor")!;
    for (const key of ["start", "end"]) {
      const color = theme.palette["selection_gradient_" + key];
      cursor.setUniform(key, color.slice(1, 7).match(/../g)!.map(pair => parseInt(pair, 16) / 255)
        .concat(color.length === 9 ? parseInt(color.slice(7), 16) / 255 : 1));
    }
    cursor.setUniform("corners", style.startsWith("ALTERNATIVE"));
    if (style.endsWith("ANIMATED")) {
      this.timer = setInterval(() => {
        if (!this.suspended && this.ring.style.width) cursor.setUniform("phase", Math.floor(performance.now() / 40) % 45 / 45);
      }, 40);
    } else cursor.setUniform("phase", -1);
    if (host.getAttribute("data-glass") !== "tiles") return;
    const layer = document.createElement("img");
    paper.parentElement!.append(layer);
    const material = this.material = this.attach(layer, "glass", glass);
    const capture = this.capture = paper.cloneNode(true) as HTMLElement;
    this.wallpapers.push(capture.querySelector<HTMLImageElement>(".hero-paper")!);
    capture.className = "silk";
    capture.style.cssText = "position:absolute;left:-20000px;top:-20000px;right:auto;bottom:auto;overflow:hidden;pointer-events:none";
    theme.apply(capture);
    document.body.append(capture);
    material.setSampler("wallpaper", capture);
    material.setUniform("roundness", this.roundness);
    material.setUniform("refraction", theme.number("glass_refraction", 0.7));
    material.setUniform("strength", theme.settings.glass_highlight === false ? 0 : theme.number("glass_rim_strength", 0.55));
    material.setUniform("blur", theme.number("glass_blur", 8, 0, 10));
  }

  private attach(image: HTMLImageElement, name: string, source: string) {
    image.className = name;
    const module = window.Polymer.glsl.createShaderModule({ label: "Silk " + name, code: surface + "\n" + source });
    const shader = image.attachShader(module);
    shader.setAttribute("point", [0, 0, 1, 0, 0, 1, 1, 1], 2);
    void shader.ready.then(() => {
      if (shader.attached) this.host.setAttribute("data-" + name + "-shader", "");
    }).catch(async error => {
      console.warn("silk:", name, error, (await module.getCompilationInfo()).messages);
    });
    return shader;
  }

  select(position: number[] | undefined, unit: number, radius = this.roundness) {
    if (!position) {
      this.ring.style.width = "";
      this.ring.style.display = "none";
      return;
    }
    const [x, y, r] = position;
    const size = 2 * r;
    const width = Math.min(unit * 24, Math.max(unit * 5, size * 0.12), size * 0.17) * this.thickness;
    this.host.style.setProperty("--stroke", width + "px");
    const style = this.ring.style;
    style.display = "block";
    style.width = style.height = size * 1.7 + "px";
    style.left = x + "px";
    style.top = y + "px";
    if (!this.cursor) return;
    this.cursor.setUniform("size", size);
    this.cursor.setUniform("roundness", radius);
    this.cursor.setUniform("thickness", width);
    this.cursor.setUniform("unit", unit);
  }

  backdrop(layout: Layout, count: number, positions: number[][], selected: number, wallpaper?: string) {
    for (const image of this.wallpapers) {
      if (wallpaper) image.setAttribute("src", wallpaper);
      else image.removeAttribute("src");
    }
    const shader = this.material;
    if (!shader || !this.capture) return;
    const { width, height, top, gutter, unit, rows, tile, cell } = layout;
    const shift = this.theme.settings.dock_on_top === true ? unit * 52 : 0;
    this.capture.style.width = width * 0.33 + "px";
    this.capture.style.height = height * 0.33 + "px";
    shader.setUniform("screen", [width, height]);
    shader.setUniform("unit", unit);
    if (layout.docket || layout.flow) {
      const cells = positions.filter(([x, , r]) => r > 0 && x + r > 0 && x - r < width)
        .sort((a, b) => a[3] - b[3]).slice(0, 64);
      shader.setUniform("count", cells.length);
      shader.setUniform("grid", [0, 0, 0, 0]);
      shader.setUniform("cells", cells.flatMap(([x, y, r]) => [x, y + shift, r, 0]));
    } else {
      shader.setUniform("count", count);
      shader.setUniform("grid", [gutter, top + shift, cell, tile / 2]);
      shader.setUniform("cells", [rows, selected, this.theme.number("hover_scale", 1, 0.5), 0]);
    }
  }

  dispose() {
    clearInterval(this.timer);
    this.cursor?.detach();
    this.material?.detach();
    this.capture?.remove();
  }
}
