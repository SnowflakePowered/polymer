import { QObject } from "../engine/object";
import { Effect } from "../engine/reactive";
import { Item } from "./item";

type Area = Readonly<{ x: number; y: number; width: number; height: number }>;

/** A DOM copy of an item's subtree that tracks its changes, standing in for a render of that item to a texture. */
export class Mirror {
  private readonly host = document.createElement("div");
  private readonly observer = new MutationObserver(() => this.schedule());
  private source: Item | null = null;
  private live = false;
  private frame = 0;

  constructor(private parent: HTMLElement) {
    Object.assign(this.host.style, { position: "absolute", left: "0px", top: "0px", pointerEvents: "none", transformOrigin: "0 0" });
  }

  follow(source: Item | null, live: boolean, width: number, height: number, rect?: Area | null) {
    const sourceWidth = source ? source.property("width")!.get() as number : 0, sourceHeight = source ? source.property("height")!.get() as number : 0;
    const area = rect && rect.width > 0 && rect.height > 0 ? rect : { x: 0, y: 0, width: sourceWidth, height: sourceHeight };
    if (source !== this.source || live !== this.live) {
      this.observer.disconnect();
      Object.assign(this, { source, live });
      if (source && live) this.observer.observe(source.node, { attributes: true, childList: true, subtree: true, characterData: true });
      this.copy();
    }
    Object.assign(this.host.style, { width: `${sourceWidth}px`, height: `${sourceHeight}px` });
    this.host.style.transform = area.width > 0 && area.height > 0 ? `scale(${width / area.width}, ${height / area.height}) translate(${-area.x}px, ${-area.y}px)` : "none";
  }

  blend(mode: string) {
    this.host.style.setProperty("mix-blend-mode", mode);
  }

  filter(value: string) {
    this.host.style.setProperty("filter", value);
  }

  copy() {
    if (!this.source) return this.host.remove();
    const clone = this.source.node.cloneNode(true) as HTMLElement;
    Object.assign(clone.style, { left: "0px", top: "0px", transform: "none", display: "block", visibility: "visible" });
    clone.querySelectorAll("video, audio").forEach(media => media.remove());
    this.host.replaceChildren(clone);
    if (this.host.parentNode !== this.parent) this.parent.appendChild(this.host);
  }

  private schedule() {
    this.frame ||= requestAnimationFrame(() => {
      this.frame = 0;
      this.copy();
    });
  }

  dispose() {
    this.observer.disconnect();
    cancelAnimationFrame(this.frame);
    this.host.remove();
  }
}

/** QtQuick `ShaderEffectSource`: shows a copy of `sourceItem`, optionally cropped to `sourceRect` and hiding the original. */
export class ShaderEffectSource extends Item {
  static override readonly properties: typeof QObject.properties = {
    sourceItem: { type: "var", value: null }, sourceRect: { type: "var", value: null }, live: { type: "bool", value: true }, hideSource: { type: "bool" },
    recursive: { type: "bool" }, textureSize: { type: "var", value: null }, mipmap: { type: "bool" }, smooth: { type: "bool", value: true },
    format: { type: "int", value: 0x1908 }, wrapMode: { type: "int" }, samples: { type: "int" }, textureMirroring: { type: "int", value: 2 },
  };
  static override readonly methods: typeof QObject.methods = ["scheduleUpdate"];
  static override readonly enums: typeof QObject.enums = {
    Alpha: 0x1906, RGB: 0x1907, RGBA: 0x1908, ClampToEdge: 0, RepeatHorizontally: 1, RepeatVertically: 2, Repeat: 3,
    NoMirroring: 0, MirrorHorizontally: 1, MirrorVertically: 2,
  };
  private readonly mirror = new Mirror(this.node);
  private hidden: Item | null = null;
  private readonly effect = new Effect(() => {
    const source = this.property("sourceItem")!.get(), item = source instanceof Item && !source.node.contains(this.node) ? source : null;
    const width = this.property("width")!.get() as number, height = this.property("height")!.get() as number;
    this.mirror.follow(item, this.property("live")!.get() as boolean, width, height, this.property("sourceRect")!.get() as Area | null);
    this.conceal(this.property("hideSource")!.get() ? item : null);
  }, "shader effect source");

  scheduleUpdate() {
    this.mirror.copy();
  }

  private conceal(item: Item | null) {
    if (this.hidden === item) return;
    this.hidden?.node.style.removeProperty("visibility");
    item?.node.style.setProperty("visibility", "hidden");
    this.hidden = item;
  }

  override componentComplete() {
    super.componentComplete();
    this.effect.evaluate();
  }

  override destroy() {
    this.effect.dispose();
    this.conceal(null);
    this.mirror.dispose();
    super.destroy();
  }
}
QObject.install(ShaderEffectSource);
