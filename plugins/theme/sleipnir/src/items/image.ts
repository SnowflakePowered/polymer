import { QObject } from "../engine/object";
import { Item } from "./item";

const FIT = ["fill", "contain", "cover", "", "", "", "none"];

export class Size extends QObject {
  static override readonly properties: typeof QObject.properties = { width: { type: "real", value: -1 }, height: { type: "real", value: -1 } };

  constructor(private owner: Image) {
    super();
  }

  override changed(name: string) {
    super.changed(name);
    this.owner.resize();
  }
}
QObject.install(Size);

/** QtQuick `Image` and `AnimatedImage`, with `status`, natural `implicitWidth`/`implicitHeight` and tiling fill modes. */
export class Image extends Item {
  static override readonly properties: typeof QObject.properties = {
    source: { type: "url" }, fillMode: { type: "int" }, status: { type: "int" }, progress: { type: "real" }, asynchronous: { type: "bool" },
    cache: { type: "bool", value: true }, mipmap: { type: "bool" }, mirror: { type: "bool" }, horizontalAlignment: { type: "int", value: 4 },
    verticalAlignment: { type: "int", value: 0x80 }, paintedWidth: { type: "real" }, paintedHeight: { type: "real" },
    playing: { type: "bool", value: true }, paused: { type: "bool" }, currentFrame: { type: "int" }, frameCount: { type: "int", value: 1 },
  };
  static override readonly methods: typeof QObject.methods = ["sourceSize"];
  static override readonly enums: typeof QObject.enums = {
    Null: 0, Ready: 1, Loading: 2, Error: 3, Stretch: 0, PreserveAspectFit: 1, PreserveAspectCrop: 2, Tile: 3, TileVertically: 4, TileHorizontally: 5, Pad: 6,
    AlignLeft: 1, AlignRight: 2, AlignHCenter: 4, AlignTop: 0x20, AlignBottom: 0x40, AlignVCenter: 0x80,
  };
  private readonly image = document.createElement("img");
  private sizeGroup: Size | null = null;
  private natural: [number, number] = [0, 0];

  constructor() {
    super();
    this.image.style.cssText = "position:absolute;left:0;top:0;width:100%;height:100%";
    this.image.addEventListener("load", () => this.loaded(true));
    this.image.addEventListener("error", () => this.loaded(false));
    this.node.appendChild(this.image);
  }

  get sourceSize() {
    return this.sizeGroup ??= new Size(this);
  }

  override changed(name: string) {
    super.changed(name);
    if (name === "source") this.load();
  }

  private load() {
    const source = this.value<string>("source");
    this.natural = [0, 0];
    this.property("status")!.store(source ? 2 : 0);
    this.property("progress")!.store(0);
    if (source) this.image.setAttribute("src", source);
    else this.image.removeAttribute("src");
    this.resize();
  }

  private loaded(ok: boolean) {
    if (this.destroyed) return;
    this.natural = ok ? [this.image.naturalWidth, this.image.naturalHeight] : [0, 0];
    this.resize();
    this.property("progress")!.store(ok ? 1 : 0);
    this.property("status")!.store(ok ? 1 : 3);
  }

  resize() {
    const [width, height] = this.natural;
    const limitWidth = this.sizeGroup?.property("width")!.peek() as number ?? -1, limitHeight = this.sizeGroup?.property("height")!.peek() as number ?? -1;
    const scale = !width || !height ? 1
      : limitWidth > 0 && limitHeight > 0 ? Math.min(limitWidth / width, limitHeight / height)
      : limitWidth > 0 ? limitWidth / width : limitHeight > 0 ? limitHeight / height : 1;
    this.property("implicitWidth")!.store(width * scale);
    this.property("implicitHeight")!.store(height * scale);
  }

  private painted(width: number, height: number) {
    const [naturalWidth, naturalHeight] = [this.value<number>("implicitWidth"), this.value<number>("implicitHeight")];
    const mode = this.value<number>("fillMode");
    if (!naturalWidth || !naturalHeight || (mode !== 1 && mode !== 2)) return mode === 6 ? [naturalWidth, naturalHeight] : [width, height];
    const ratio = mode === 1 ? Math.min(width / naturalWidth, height / naturalHeight) : Math.max(width / naturalWidth, height / naturalHeight);
    return [naturalWidth * ratio, naturalHeight * ratio];
  }

  protected override paint() {
    super.paint();
    const mode = this.value<number>("fillMode"), tiled = mode >= 3 && mode <= 5, source = this.value<string>("source");
    const horizontal = { 1: "0%", 2: "100%" }[this.value<number>("horizontalAlignment") & 0xf] ?? "50%";
    const vertical = { 0x20: "0%", 0x40: "100%" }[this.value<number>("verticalAlignment") & 0xf0] ?? "50%";
    this.image.style.setProperty("visibility", tiled || this.value<number>("status") !== 1 ? "hidden" : "visible");
    this.image.style.setProperty("object-fit", FIT[mode] || "fill");
    this.image.style.setProperty("object-position", `${horizontal} ${vertical}`);
    this.image.style.setProperty("transform", this.value<boolean>("mirror") ? "scaleX(-1)" : "none");
    const tile = [mode === 4 ? "100%" : `${this.value<number>("implicitWidth")}px`, mode === 5 ? "100%" : `${this.value<number>("implicitHeight")}px`];
    this.css("background-image", tiled && source ? `url("${source}")` : "none");
    this.css("background-repeat", ["repeat", "repeat-y", "repeat-x"][mode - 3] ?? "no-repeat");
    this.css("background-size", tile.join(" "));
    this.css("background-position", `${horizontal} ${vertical}`);
    const [width, height] = this.painted(this.value<number>("width"), this.value<number>("height"));
    this.property("paintedWidth")!.store(width);
    this.property("paintedHeight")!.store(height);
  }

  override destroy() {
    this.sizeGroup?.destroy();
    super.destroy();
  }
}
QObject.install(Image);
