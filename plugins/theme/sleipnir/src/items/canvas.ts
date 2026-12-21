import { Color } from "../engine/color";
import { QObject } from "../engine/object";
import { Item } from "./item";

type Matrix = [number, number, number, number, number, number];
type State = { matrix: Matrix; fillStyle: unknown; strokeStyle: unknown; lineWidth: number; lineCap: string; lineJoin: string; globalAlpha: number; font: string; textAlign: string; textBaseline: string };

const TAU = Math.PI * 2;
const ANCHORS: Readonly<Record<string, string>> = { left: "start", start: "start", center: "middle", right: "end", end: "end" };
const BASELINES: Readonly<Record<string, string>> = { top: "hanging", hanging: "hanging", middle: "middle", bottom: "text-after-edge", alphabetic: "alphabetic" };

/** A canvas gradient, written out as an SVG gradient definition. */
class CanvasGradient {
  private stops: string[] = [];

  constructor(readonly id: string, private kind: "linearGradient" | "radialGradient", private attributes: string) {}

  addColorStop(offset: number, color: unknown) {
    this.stops.push(`<stop offset="${offset}" stop-color="${Color.css(color)}"/>`);
  }

  svg() {
    return `<${this.kind} id="${this.id}" gradientUnits="userSpaceOnUse" ${this.attributes}>${this.stops.join("")}</${this.kind}>`;
  }
}

/** The `Context2D` a QML `Canvas` hands out: it records drawing as SVG, since the shell has no raster canvas. */
export class Context2D {
  private state: State = { matrix: [1, 0, 0, 1, 0, 0], fillStyle: "#000000", strokeStyle: "#000000", lineWidth: 1, lineCap: "butt", lineJoin: "miter", globalAlpha: 1, font: "10px sans-serif", textAlign: "start", textBaseline: "alphabetic" };
  private stack: State[] = [];
  private path: string[] = [];
  private point: [number, number] | null = null;
  private start: [number, number] | null = null;
  private shapes: string[] = [];
  private gradients: CanvasGradient[] = [];

  constructor(readonly canvas: Canvas) {
    for (const name of Object.keys(this.state).filter(name => name !== "matrix")) {
      Object.defineProperty(this, name, { get: () => this.state[name as keyof State], set: value => Object.assign(this.state, { [name]: value }), enumerable: true });
    }
  }

  svg(width: number, height: number) {
    const defs = this.gradients.length ? `<defs>${this.gradients.map(gradient => gradient.svg()).join("")}</defs>` : "";
    return `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}">${defs}${this.shapes.join("")}</svg>`;
  }

  get empty() {
    return !this.shapes.length;
  }

  private map(x: number, y: number): [number, number] {
    const [a, b, c, d, e, f] = this.state.matrix;
    return [a * x + c * y + e, b * x + d * y + f];
  }

  private paint(style: unknown) {
    return style instanceof CanvasGradient ? `url(#${style.id})` : Color.css(style);
  }

  reset() {
    Object.assign(this, { shapes: [], gradients: [], stack: [], path: [], point: null, start: null });
    this.state = { ...this.state, matrix: [1, 0, 0, 1, 0, 0], globalAlpha: 1 };
  }

  save() {
    this.stack.push({ ...this.state });
  }

  restore() {
    this.state = this.stack.pop() ?? this.state;
  }

  transform(a: number, b: number, c: number, d: number, e: number, f: number) {
    const [m0, m1, m2, m3, m4, m5] = this.state.matrix;
    this.state.matrix = [m0 * a + m2 * b, m1 * a + m3 * b, m0 * c + m2 * d, m1 * c + m3 * d, m0 * e + m2 * f + m4, m1 * e + m3 * f + m5];
  }

  setTransform(a: number, b: number, c: number, d: number, e: number, f: number) {
    this.state.matrix = [a, b, c, d, e, f];
  }

  resetTransform() {
    this.state.matrix = [1, 0, 0, 1, 0, 0];
  }

  translate(x: number, y: number) {
    this.transform(1, 0, 0, 1, x, y);
  }

  scale(x: number, y: number) {
    this.transform(x, 0, 0, y, 0, 0);
  }

  rotate(angle: number) {
    this.transform(Math.cos(angle), Math.sin(angle), -Math.sin(angle), Math.cos(angle), 0, 0);
  }

  beginPath() {
    Object.assign(this, { path: [], point: null, start: null });
  }

  closePath() {
    if (!this.path.length) return;
    this.path.push("Z");
    this.point = this.start;
  }

  moveTo(x: number, y: number) {
    this.point = this.start = this.map(x, y);
    this.path.push(`M${this.point.join(" ")}`);
  }

  lineTo(x: number, y: number) {
    if (!this.point) return this.moveTo(x, y);
    this.point = this.map(x, y);
    this.path.push(`L${this.point.join(" ")}`);
  }

  bezierCurveTo(c1x: number, c1y: number, c2x: number, c2y: number, x: number, y: number) {
    if (!this.point) this.moveTo(c1x, c1y);
    this.point = this.map(x, y);
    this.path.push(`C${[...this.map(c1x, c1y), ...this.map(c2x, c2y), ...this.point].join(" ")}`);
  }

  quadraticCurveTo(cx: number, cy: number, x: number, y: number) {
    if (!this.point) this.moveTo(cx, cy);
    this.point = this.map(x, y);
    this.path.push(`Q${[...this.map(cx, cy), ...this.point].join(" ")}`);
  }

  arcTo(x1: number, y1: number) {
    this.lineTo(x1, y1);
  }

  rect(x: number, y: number, width: number, height: number) {
    this.moveTo(x, y);
    this.lineTo(x + width, y);
    this.lineTo(x + width, y + height);
    this.lineTo(x, y + height);
    this.closePath();
  }

  roundedRect(x: number, y: number, width: number, height: number, xRadius: number, yRadius = xRadius) {
    const rx = Math.min(xRadius, width / 2), ry = Math.min(yRadius, height / 2);
    this.moveTo(x + rx, y);
    this.ellipse(x + width - rx, y + ry, rx, ry, 0, -Math.PI / 2, 0);
    this.ellipse(x + width - rx, y + height - ry, rx, ry, 0, 0, Math.PI / 2);
    this.ellipse(x + rx, y + height - ry, rx, ry, 0, Math.PI / 2, Math.PI);
    this.ellipse(x + rx, y + ry, rx, ry, 0, Math.PI, Math.PI * 1.5);
    this.closePath();
  }

  arc(x: number, y: number, radius: number, start: number, end: number, anticlockwise = false) {
    this.ellipse(x, y, radius, radius, 0, start, end, anticlockwise);
  }

  ellipse(x: number, y: number, rx: number, ry: number, rotation: number, start: number, end: number, anticlockwise = false) {
    let sweep = end - start;
    if (!anticlockwise && sweep < 0) sweep = sweep % TAU + TAU;
    if (anticlockwise && sweep > 0) sweep = sweep % TAU - TAU;
    sweep = Math.max(-TAU, Math.min(TAU, sweep));
    const at = (angle: number): [number, number] => {
      const px = rx * Math.cos(angle), py = ry * Math.sin(angle);
      return [x + px * Math.cos(rotation) - py * Math.sin(rotation), y + px * Math.sin(rotation) + py * Math.cos(rotation)];
    };
    this.lineTo(...at(start));
    const steps = Math.max(1, Math.ceil(Math.abs(sweep) / (Math.PI / 2) - 1e-9)), step = sweep / steps, k = 4 / 3 * Math.tan(step / 4);
    for (let index = 0; index < steps; index++) {
      const a = start + step * index, b = a + step, [ax, ay] = at(a), [bx, by] = at(b), [ta, tb] = [at(a + Math.PI / 2), at(b + Math.PI / 2)];
      this.bezierCurveTo(ax + (ta[0] - x) * k, ay + (ta[1] - y) * k, bx - (tb[0] - x) * k, by - (tb[1] - y) * k, bx, by);
    }
  }

  private emit(fill: string, stroke: string) {
    if (!this.path.length) return;
    const width = this.state.lineWidth * Math.sqrt(Math.abs(this.state.matrix[0] * this.state.matrix[3] - this.state.matrix[1] * this.state.matrix[2]));
    const strokeAttributes = stroke === "none" ? "" : ` stroke-width="${width}" stroke-linecap="${this.state.lineCap}" stroke-linejoin="${this.state.lineJoin}"`;
    this.shapes.push(`<path d="${this.path.join("")}" fill="${fill}" stroke="${stroke}"${strokeAttributes} opacity="${this.state.globalAlpha}"/>`);
  }

  fill() {
    this.emit(this.paint(this.state.fillStyle), "none");
  }

  stroke() {
    this.emit("none", this.paint(this.state.strokeStyle));
  }

  fillRect(x: number, y: number, width: number, height: number) {
    const path = this.path;
    this.beginPath();
    this.rect(x, y, width, height);
    this.fill();
    this.path = path;
  }

  strokeRect(x: number, y: number, width: number, height: number) {
    const path = this.path;
    this.beginPath();
    this.rect(x, y, width, height);
    this.stroke();
    this.path = path;
  }

  clearRect(x: number, y: number, width: number, height: number) {
    const [left, top] = this.map(x, y), [right, bottom] = this.map(x + width, y + height);
    if (left <= 0 && top <= 0 && right >= this.canvas.width && bottom >= this.canvas.height) this.shapes = [];
  }

  private text(text: string, x: number, y: number, paint: string) {
    const [px, py] = this.map(x, y), size = /(\d+(?:\.\d+)?)px/.exec(this.state.font)?.[1] ?? "10", family = this.state.font.replace(/^.*?\d+(?:\.\d+)?px\s*/, "") || "sans-serif";
    const escaped = String(text).replace(/&/g, "&amp;").replace(/</g, "&lt;");
    this.shapes.push(`<text x="${px}" y="${py}" font-size="${size}" font-family="${family.replace(/"/g, "'")}" text-anchor="${ANCHORS[this.state.textAlign] ?? "start"}" dominant-baseline="${BASELINES[this.state.textBaseline] ?? "alphabetic"}" ${paint} opacity="${this.state.globalAlpha}">${escaped}</text>`);
  }

  fillText(text: string, x: number, y: number) {
    this.text(text, x, y, `fill="${this.paint(this.state.fillStyle)}"`);
  }

  strokeText(text: string, x: number, y: number) {
    this.text(text, x, y, `fill="none" stroke="${this.paint(this.state.strokeStyle)}"`);
  }

  measureText(text: string) {
    return { width: String(text).length * (Number(/(\d+(?:\.\d+)?)px/.exec(this.state.font)?.[1]) || 10) * 0.55 };
  }

  createLinearGradient(x0: number, y0: number, x1: number, y1: number) {
    const [ax, ay] = this.map(x0, y0), [bx, by] = this.map(x1, y1), gradient = new CanvasGradient(`g${this.gradients.length}`, "linearGradient", `x1="${ax}" y1="${ay}" x2="${bx}" y2="${by}"`);
    this.gradients.push(gradient);
    return gradient;
  }

  createRadialGradient(x0: number, y0: number, _r0: number, x1: number, y1: number, r1: number) {
    const [fx, fy] = this.map(x0, y0), [cx, cy] = this.map(x1, y1), gradient = new CanvasGradient(`g${this.gradients.length}`, "radialGradient", `fx="${fx}" fy="${fy}" cx="${cx}" cy="${cy}" r="${r1}"`);
    this.gradients.push(gradient);
    return gradient;
  }

  drawImage(image: unknown, x = 0, y = 0, width?: number, height?: number) {
    const url = image instanceof Item ? image.property("source")?.get() : image;
    if (typeof url !== "string" || !url) return;
    const [px, py] = this.map(x, y);
    this.shapes.push(`<image href="${url}" x="${px}" y="${py}"${width === undefined ? "" : ` width="${width}" height="${height}"`} opacity="${this.state.globalAlpha}"/>`);
  }

  clip() {}

  getImageData(x: number, y: number, width: number, height: number) {
    return { x, y, width, height, data: new Uint8ClampedArray(Math.max(0, width * height * 4)) };
  }

  putImageData() {}
}

/** QtQuick `Canvas`: emits `paint` when it needs drawing and shows what the handlers drew through its `Context2D`. */
export class Canvas extends Item {
  static override readonly properties: typeof QObject.properties = {
    available: { type: "bool", value: true }, contextType: { type: "string" }, canvasSize: { type: "var", value: null },
    renderTarget: { type: "int" }, renderStrategy: { type: "int" },
  };
  static override readonly signals: typeof QObject.signals = { paint: ["region"], painted: [], imageLoaded: [] };
  static override readonly methods: typeof QObject.methods = [
    "getContext", "requestPaint", "markDirty", "loadImage", "unloadImage", "isImageLoaded", "isImageLoading", "isImageError", "toDataURL", "requestAnimationFrame", "cancelRequestAnimationFrame",
  ];
  static override readonly enums: typeof QObject.enums = { Image: 0, FramebufferObject: 1, Immediate: 0, Threaded: 1, Cooperative: 2 };
  private drawing: Context2D | null = null;
  private pending = 0;
  private image = "";

  getContext() {
    if (!this.drawing) {
      this.drawing = new Context2D(this);
      this.property("contextType")!.store("2d");
    }
    return this.drawing;
  }

  requestPaint() {
    this.pending ||= requestAnimationFrame(() => {
      this.pending = 0;
      this.signal("paint")!.emit({ x: 0, y: 0, width: this.width, height: this.height });
      const svg = this.drawing && !this.drawing.empty ? this.drawing.svg(this.width, this.height) : "";
      this.image = svg ? `url("data:image/svg+xml;utf8,${encodeURIComponent(svg)}")` : "";
      this.repaint();
      this.signal("painted")!.emit();
    });
  }

  markDirty() {
    this.requestPaint();
  }

  loadImage() {
    this.signal("imageLoaded")!.emit();
  }

  unloadImage() {}

  isImageLoaded() {
    return true;
  }

  isImageLoading() {
    return false;
  }

  isImageError() {
    return false;
  }

  toDataURL() {
    return this.drawing ? `data:image/svg+xml;utf8,${encodeURIComponent(this.drawing.svg(this.width, this.height))}` : "";
  }

  requestAnimationFrame(callback: (time: number) => void) {
    return requestAnimationFrame(callback);
  }

  cancelRequestAnimationFrame(handle: number) {
    cancelAnimationFrame(handle);
  }

  protected override paint() {
    super.paint();
    this.css("background-image", this.image || "none");
    this.css("background-size", "100% 100%");
  }

  override changed(name: string) {
    super.changed(name);
    if (this.completed && (name === "width" || name === "height")) this.requestPaint();
  }

  override componentComplete() {
    super.componentComplete();
    this.requestPaint();
  }

  override destroy() {
    cancelAnimationFrame(this.pending);
    super.destroy();
  }
}
QObject.install(Canvas);
