import { FocusMotion } from "./motion";
import { android } from "@polymer-fe/frontend/platform";
import type { GlslShader } from "@polymer-fe/frontend/types/glsl";
import type { Tile } from "./library";
import type { Layout } from "./layout";
import type { Cocoon } from "./theme";
import surface from "./surface.wgsl?raw";
import focus from "./focus.wgsl?raw";
import glass from "./glass.wgsl?raw";

export class Effects {
  private paused = false;
  private animated: boolean;
  private capture?: HTMLElement;
  private wallpapers: HTMLImageElement[] = [];
  private ring = document.createElement("img");
  private cursor?: GlslShader;
  private material?: GlslShader;
  private timer = 0;
  private motion: FocusMotion;
  private outline = document.createElement("div");
  private lastShape = "";
  private roundness: number;
  private thickness: number;

  constructor(private theme: Cocoon, private host: HTMLElement, paper?: HTMLElement) {
    this.roundness = theme.number("icon_roundness", 4 / 23, 0, 0.5);
    this.thickness = Math.round(theme.number("highlight_thickness", 1, 0.5) * 20) / 20;
    if (paper) {
      const hero = document.createElement("img");
      hero.className = "wallpaper hero-paper";
      this.wallpapers.push(hero);
      paper.append(hero);
    }
    const parent = paper?.parentElement ?? host;
    this.motion = new FocusMotion(String(theme.settings.animation_speed ?? "FAST"), point => this.place(point));
    this.outline.className = "focus outline";
    parent.append(this.outline);
    const style = host.getAttribute("data-cursor")!;
    this.animated = style.endsWith("ANIMATED") && theme.palette.selection_gradient_start !== theme.palette.selection_gradient_end;
    if (this.animated) this.animate();
    if (android || !window.Polymer?.glsl || !this.ring.attachShader) return;
    parent.append(this.ring);
    const cursor = this.cursor = this.attach(this.ring, "focus", focus);
    for (const key of ["start", "end"]) {
      const color = theme.palette["selection_gradient_" + key];
      cursor.setUniform(key, color.slice(1, 7).match(/../g)!.map(pair => parseInt(pair, 16) / 255)
        .concat(color.length === 9 ? parseInt(color.slice(7), 16) / 255 : 1));
    }
    cursor.setUniform("corners", style.startsWith("ALTERNATIVE"));
    cursor.setUniform("phase", style.endsWith("ANIMATED") ? FocusMotion.phase(performance.now()) : -1);
    if (!paper || host.getAttribute("data-glass") !== "tiles" || paper.querySelector("video")) return;
    const layer = document.createElement("img");
    paper.parentElement!.append(layer);
    const material = this.material = this.attach(layer, "glass", glass);
    const capture = this.capture = paper.cloneNode(true) as HTMLElement;
    this.wallpapers.push(capture.querySelector<HTMLImageElement>(".hero-paper")!);
    capture.className = "silk paper";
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
      if (!shader.attached) return;
      this.host.setAttribute("data-" + name + "-shader", "");
      if (name === "focus") this.motion.redraw();
    }).catch(async error => {
      console.warn("silk:", name, error, (await module.getCompilationInfo()).messages);
    });
    return shader;
  }

  set suspended(value: boolean) {
    if (value === this.paused) return;
    this.paused = value;
    if (value) cancelAnimationFrame(this.timer);
    else if (this.animated) this.animate();
  }

  private animate() {
    if (this.outline.style.width || this.ring.style.width) {
      const phase = FocusMotion.phase(performance.now());
      if (this.cursor?.attached) this.cursor.setUniform("phase", phase);
      else FocusMotion.sweep(this.outline, phase);
    }
    this.timer = requestAnimationFrame(() => this.animate());
  }

  select(position: number[] | undefined, unit: number, radius = this.roundness) {
    if (!position) {
      this.motion.clear();
      this.outline.style.width = this.ring.style.width = "";
      this.outline.style.display = this.ring.style.display = "none";
      return;
    }
    this.motion.select([position[0], position[1], position[2] * 2, radius, unit]);
  }

  private place([x, y, size, radius, unit]: number[]) {
    const width = Math.min(unit * 24, Math.max(unit * 5, size * 0.12), size * 0.17) * this.thickness;
    const shader = this.cursor;
    const node = shader?.attached ? this.ring : this.outline;
    const style = node.style;
    style.display = "block";
    style.left = x + "px";
    style.top = y + "px";
    style.width = style.height = (shader?.attached ? size * 1.7 : size + 2 * width) + "px";
    if (node === this.outline) this.shape(width / (size + width * 2), radius);
    if (!shader) return;
    shader.setUniform("size", size);
    shader.setUniform("roundness", radius);
    shader.setUniform("thickness", width);
    shader.setUniform("unit", unit);
  }

  private shape(inset: number, radius: number) {
    const line = Math.round(inset * 1000);
    const corner = Math.round((1000 - line * 2) * radius + line);
    const key = line + "/" + corner;
    if (this.lastShape === key) return;
    this.lastShape = key;
    const corners = this.host.getAttribute("data-cursor")?.startsWith("ALTERNATIVE");
    const dash = corners ? ' stroke-dasharray="15 10" stroke-dashoffset="7.5" stroke-linecap="round" pathLength="100"' : "";
    const mask = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 1000"><rect x="' + line / 2 + '" y="' + line / 2 +
      '" width="' + (1000 - line) + '" height="' + (1000 - line) + '" rx="' + (corner - line / 2) +
      '" stroke="white" stroke-width="' + line + '" fill="none"' + dash + '/></svg>';
    const style = this.outline.style;
    style.borderRadius = corner / 10 + "%";
    style.setProperty("--opening", 'url("data:image/svg+xml,' + encodeURIComponent(mask) + '")');
    style.setProperty("--inset", line / 10 + "%");
    style.setProperty("--inside", radius * 100 + "%");
  }

  wallpaper(wallpaper?: string) {
    for (const image of this.wallpapers) {
      if (image.getAttribute("src") === (wallpaper ?? null)) continue;
      if (wallpaper) image.setAttribute("src", wallpaper);
      else image.removeAttribute("src");
    }
  }

  backdrop(layout: Layout, tiles: Tile[], positions: number[][], moving = false) {
    const shader = this.material;
    if (!shader || !this.capture) return;
    const { width, height, top, gutter, unit, rows, tile, cell } = layout;
    const shift = this.theme.settings.dock_on_top === true ? unit * 52 : 0;
    this.capture.style.width = width * 0.33 + "px";
    this.capture.style.height = height * 0.33 + "px";
    shader.setUniform("screen", [width, height]);
    shader.setUniform("unit", unit);
    if (layout.docket || layout.flow || moving) {
      const cells = positions.filter(([x, , r], i) => !tiles[i]?.standalone && r > 0 && x + r > 0 && x - r < width)
        .sort((a, b) => a[3] - b[3]).slice(0, 64);
      shader.setUniform("count", cells.length);
      shader.setUniform("grid", [0, 0, 0, 0]);
      shader.setUniform("cells", cells.flatMap(([x, y, r]) => [x, y + shift, r, 0]));
    } else {
      shader.setUniform("count", tiles.length);
      shader.setUniform("grid", [gutter, top + shift, cell, tile / 2]);
      shader.setUniform("cells", [rows, 0, 0, 0, ...tiles.slice(0, 252).map(tile => tile.standalone ? 1 : 0)]);
    }
  }

  dispose() {
    cancelAnimationFrame(this.timer);
    this.motion.clear();
    this.cursor?.detach();
    this.material?.detach();
    this.capture?.remove();
  }
}
