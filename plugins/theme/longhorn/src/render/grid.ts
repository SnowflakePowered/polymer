import { ThemeElement, type ThemeView } from "../theme/model";
import { ListComponent } from "./lists";

export class ImageGridComponent extends ListComponent {
  private camera = 0;
  private selectedTemplate?: ThemeElement;
  private tileSize?: readonly [number, number];
  private previous = -1;
  private animation = 0;
  private progress = 1;

  configure(view: ThemeView) {
    const base = view.element("default", "gridtile") ?? new ThemeElement();
    const selected = base.clone();
    view.element("selected", "gridtile")?.properties.forEach((value, name) => selected.properties.set(name, value));
    this.tileSize = base.pair("size");
    this.selectedTemplate = this.tile(view, selected, true);
    this.template = this.tile(view, base, false);
  }

  private static decorate(view: ThemeView, template: ThemeElement, active: boolean) {
    for (const part of ["background", "image", "marquee", "favorite", "text"]) {
      const key = part === "text" ? "gridtile" : "gridtile." + part;
      const base = part === "text" ? view.element(key, "text") ?? view.element("gridtile.text", "text") : view.element(key);
      const override = active ? view.element(key + ":selected") ?? view.element(key + "_selected") ?? view.element("gridtile." + part + ":selected") : undefined;
      if (!base && !override) continue;
      const name = { background: "tileBackground", text: "label" }[part] ?? part;
      let child = template.child(name);
      if (!child) {
        child = new ThemeElement();
        child.type = (override ?? base)!.type;
        template.children.push([name, child]);
      }
      for (const source of [base, override]) {
        if (!source) continue;
        child.type = source.type;
        if (source.has("size") || source.has("minSize") || source.has("maxSize")) {
          for (const size of ["size", "minSize", "maxSize"]) child.properties.delete(size);
        }
        source.properties.forEach((value, property) => child!.properties.set(property, value));
        source.bindings.forEach((value, property) => child!.bindings.set(property, value));
        source.storyboards.forEach((value, event) => child!.storyboards.set(event, value));
      }
      if (part === "marquee" && !child.has("path")) child.bindings.set("path", "{game:marquee}");
      if (part === "favorite" && !child.has("visible")) child.bindings.set("visible", "{game:favorite}");
      if (part === "background") child.properties.set("zIndex", -1);
    }
  }

  private tile(view: ThemeView, style: ThemeElement, active: boolean) {
    const template = this.template?.clone() ?? ListComponent.artworkTemplate(this.string("imageSource", "thumbnail"), 0.9);
    const padding = style.properties.get("padding");
    if (padding) template.properties.set("padding", padding);
    const image = template.child("image") ?? template.child("logo");
    if (image) {
      const mode = style.string("imageSizeMode", "maxSize");
      if (style.has("imageSizeMode") || padding) {
        image.properties.delete("maxSize");
        image.properties.set(mode, [1, 1]);
      }
      image.properties.set("color", style.number("imageColor", image.number("color", 0xffffffff)));
      if (style.has("reflexion")) image.properties.set("reflexion", style.pair("reflexion")!);
      if (this.string("gameImage")) image.properties.set("default", this.string("gameImage"));
    }
    const path = style.string("backgroundImage", this.string("logoBackgroundImage"));
    if (path || style.has("backgroundColor") || style.has("backgroundCenterColor") || style.has("backgroundEdgeColor")) {
      const background = new ThemeElement();
      background.type = path ? "ninepatch" : "rectangle";
      background.properties.set("path", path).set("zIndex", -1).set("color", style.number("backgroundColor", 0xffffffff));
      background.properties.set("cornerSize", style.pair("backgroundCornerSize") ?? [16, 16]);
      for (const name of ["Center", "Edge"]) {
        const color = style.properties.get("background" + name + "Color");
        if (color !== undefined) background.properties.set(name.toLowerCase() + "Color", color);
      }
      if (style.string("selectionMode") === "image") background.properties.set("fitImage", true);
      template.children.unshift(["tileBackground", background]);
    }
    ImageGridComponent.decorate(view, template, active);
    const delay = this.number("showVideoAtDelay", -1);
    if (active && delay >= 0) {
      const video = (view.element("gridtile", "video") ?? view.element("gridtile.video", "video"))?.clone() ?? new ThemeElement();
      video.type = "video";
      video.properties.delete("path");
      video.bindings.delete("path");
      video.properties.set("delay", delay / 1000).set("zIndex", video.number("zIndex", 2));
      if (!video.has("size") && !video.has("minSize") && !video.has("maxSize")) video.properties.set("maxSize", [1, 1]);
      if (!video.has("pos")) video.properties.set("origin", [0.5, 0.5]).set("pos", [0.5, 0.5]);
      video.bindings.set("clip", "{game:video}");
      template.children.push(["tileVideo", video]);
    }
    return template;
  }

  move(delta: number, wrap: boolean) {
    const old = this.cursor;
    if (!super.move(delta, wrap)) return false;
    this.previous = old;
    for (const index of [old, this.cursor]) {
      const item = this.items.get(index);
      item?.stop(false);
      item?.node.remove();
      this.items.delete(index);
    }
    if (this.bool("animateSelection", true)) {
      cancelAnimationFrame(this.animation);
      const start = performance.now();
      const tick = (now: number) => {
        this.progress = 1 - Math.max(0, 1 - (now - start) / 180) ** 3;
        this.invalidate();
        if (this.progress < 1) this.animation = requestAnimationFrame(tick);
      };
      tick(start);
    }
    return true;
  }

  stop(restore: boolean) {
    cancelAnimationFrame(this.animation);
    super.stop(restore);
  }

  get vertical() {
    return this.string("scrollDirection", "vertical") !== "horizontal";
  }

  private grid() {
    const [left, top, widthAvailable, heightAvailable] = this.clientRect();
    const tile = this.tileSize;
    const fit = (available: number, size: number) => Math.max(1, size ? Math.floor(available / size) : 1);
    const layout = this.pair("autoLayout") ?? (tile ? [fit(widthAvailable, tile[0] * this.screen.width), fit(heightAvailable, tile[1] * this.screen.height)] : [4, 3]);
    const proportion = this.number("cellProportion", 1) || 1;
    const ratio = this.box.h ? this.box.w / this.box.h : 16 / 9;
    const columns = Math.max(1, layout[0] || Math.round(layout[1] * ratio / proportion));
    const rows = Math.max(1, layout[1] || Math.round(layout[0] / ratio * proportion));
    const margin = this.pair("margin") ?? [0, 0];
    const [mx, my] = margin.map((value, axis) => Math.abs(value) < 1 ? value * (axis ? this.screen.height : this.screen.width) : value);
    const width = (widthAvailable - mx * (columns - 1)) / columns;
    const height = (heightAvailable - my * (rows - 1)) / rows;
    return { columns, rows, mx, my, width, height, left, top };
  }

  step(action: string, direction = "") {
    const { columns, rows } = this.grid();
    if (action === "previous") return this.move(-columns * rows, false);
    if (action === "next") return this.move(columns * rows, false);
    if (action !== "move") return false;
    const across = this.vertical ? columns : rows;
    const steps: Record<string, number> = this.vertical
      ? { left: -1, right: 1, up: -across, down: across }
      : { up: -1, down: 1, left: -across, right: across };
    return this.move(steps[direction] ?? 0, this.bool("scrollLoop", false));
  }

  protected paint(autoWidth: boolean, autoHeight: boolean) {
    super.paint(autoWidth, autoHeight);
    if (this.entries.length === 0) return;
    const { columns, rows, mx, my, width, height, left, top } = this.grid();
    const across = this.vertical ? columns : rows, along = this.vertical ? rows : columns;
    const line = Math.floor(this.cursor / across);
    const lines = Math.ceil(this.entries.length / across);
    const mode = this.string("centerSelection");
    const centered = mode === "true" || mode === "partial";
    const first = centered ? line - Math.floor(along / 2) : Math.min(Math.max(this.camera, line - along + 1), line);
    this.camera = mode === "true" ? first : Math.max(0, Math.min(first, Math.max(0, lines - along)));
    const visible = new Set<number>();
    const zoom = this.number("autoLayoutSelectedZoom", 1);
    for (let slot = 0; slot < along * across; slot++) {
      const offset = Math.floor(slot / across), cross = slot % across;
      const raw = offset + this.camera;
      const lineIndex = this.bool("scrollLoop", false) && lines >= along ? (raw + lines) % lines : raw;
      const index = lineIndex * across + cross;
      if (index < 0 || index >= this.entries.length) continue;
      visible.add(index);
      const [column, row] = this.vertical ? [cross, offset] : [offset, cross];
      const item = this.item(index, index === this.cursor ? this.selectedTemplate : this.template);
      item.place(left + column * (width + mx), top + row * (height + my), width, height);
      const amount = index === this.cursor ? this.progress : index === this.previous ? 1 - this.progress : 0;
      item.set("scaleOrigin", [0.5, 0.5]);
      item.set("scale", 1 + (zoom - 1) * amount);
      item.set("zIndex", index === this.cursor ? 1 : 0);
    }
    this.prune(visible);
    this.scrollbar(this.camera, along, lines, this.vertical);
    [...this.items.values()].sort((a, b) => a.zIndex - b.zIndex).forEach(item => this.node.appendChild(item.node));
  }
}
