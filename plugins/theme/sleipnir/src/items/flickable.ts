import { QObject } from "../engine/object";
import { Cell, Effect } from "../engine/reactive";
import { Flick, type FlickHost } from "./flick";
import { Item } from "./item";

/** QtQuick `Flickable`: children live in a `contentItem` offset by `contentX`/`contentY`, scrolled by script, wheel or drag. */
export class Flickable extends Item implements FlickHost {
  static override readonly properties: typeof QObject.properties = {
    horizontalVelocity: { type: "real" }, verticalVelocity: { type: "real" },
    contentX: { type: "real" }, contentY: { type: "real" }, contentWidth: { type: "real", value: -1 }, contentHeight: { type: "real", value: -1 },
    contentItem: { type: "var", value: null }, flickableDirection: { type: "int" }, interactive: { type: "bool", value: true },
    boundsBehavior: { type: "int" }, moving: { type: "bool" }, flicking: { type: "bool" }, dragging: { type: "bool" }, originX: { type: "real" }, originY: { type: "real" },
    atXBeginning: { type: "bool", value: true }, atXEnd: { type: "bool" }, atYBeginning: { type: "bool", value: true }, atYEnd: { type: "bool" },
    maximumFlickVelocity: { type: "real", value: 2500 }, flickDeceleration: { type: "real", value: 1500 },
    leftMargin: { type: "real" }, rightMargin: { type: "real" }, topMargin: { type: "real" }, bottomMargin: { type: "real" }, boundsMovement: { type: "int" },
  };
  static override readonly signals: typeof QObject.signals = { movementStarted: [], movementEnded: [], flickStarted: [], flickEnded: [], dragStarted: [], dragEnded: [] };
  static override readonly methods: typeof QObject.methods = ["returnToBounds", "cancelFlick", "flick", "resizeContent"];
  static override readonly enums: typeof QObject.enums = { AutoFlickDirection: 0, HorizontalFlick: 1, VerticalFlick: 2, HorizontalAndVerticalFlick: 3, StopAtBounds: 0, DragOverBounds: 1, OvershootBounds: 2, DragAndOvershootBounds: 3 };
  readonly content = new Item();
  private effect = new Effect(() => this.track(), "flickable");
  private readonly flicker = new Flick(this);

  constructor() {
    super();
    this.content.parent = this;
    this.property("contentItem")!.store(this.content);
    this.node.style.setProperty("pointer-events", "auto");
    this.node.addEventListener("wheel", event => {
      if (this.wheel(event as WheelEvent)) event.stopPropagation();
    });
  }

  flickEnabled() {
    return this.enabled && !!this.property("interactive")!.peek();
  }

  flickAxes(): readonly [boolean, boolean] {
    const direction = this.property("flickableDirection")!.peek() as number;
    return direction ? [(direction & 1) !== 0, (direction & 2) !== 0] : [this.content.width > this.width, this.content.height > this.height];
  }

  flickPosition(): readonly [number, number] {
    return [this.property("contentX")!.peek() as number, this.property("contentY")!.peek() as number];
  }

  flickLimit(): readonly [number, number] {
    const right = this.property("rightMargin")!.peek() as number, bottom = this.property("bottomMargin")!.peek() as number;
    return [Math.max(0, this.content.width + right - this.width), Math.max(0, this.content.height + bottom - this.height)];
  }

  flickDecay() {
    return this.property("flickDeceleration")!.peek() as number;
  }

  flickMaximum() {
    return this.property("maximumFlickVelocity")!.peek() as number;
  }

  flickTo(x: number, y: number) {
    Object.assign(this, { contentX: x, contentY: y });
  }

  private wheel(event: WheelEvent) {
    if (!this.flickEnabled()) return false;
    const scale = event.deltaMode === 1 ? 40 : 1, x = this.property("contentX")!.peek() as number, y = this.property("contentY")!.peek() as number;
    const nextX = Math.max(0, Math.min(this.content.width - this.width, x + event.deltaX * scale)), nextY = Math.max(0, Math.min(this.content.height - this.height, y + event.deltaY * scale));
    if (!Number.isFinite(nextX + nextY) || nextX === x && nextY === y) return false;
    this.signal("movementStarted")!.emit();
    Object.assign(this, { contentX: nextX, contentY: nextY });
    this.signal("movementEnded")!.emit();
    return true;
  }

  override adopt(child: QObject) {
    if (child instanceof Item) child.parent = this.content;
    else this.own(child);
  }

  private track() {
    const width = this.property("contentWidth")!.get() as number, height = this.property("contentHeight")!.get() as number;
    const x = this.property("contentX")!.get() as number, y = this.property("contentY")!.get() as number;
    const rect = width < 0 || height < 0 ? this.content.childrenRect : null;
    const fullWidth = width < 0 ? rect!.x + rect!.width : width, fullHeight = height < 0 ? rect!.y + rect!.height : height;
    const viewWidth = this.width, viewHeight = this.height;
    Cell.untracked(() => {
      Object.assign(this.content, { x: -x, y: -y, width: fullWidth, height: fullHeight });
      Object.assign(this, { atXBeginning: x <= 0, atYBeginning: y <= 0, atXEnd: x + viewWidth >= fullWidth, atYEnd: y + viewHeight >= fullHeight });
    });
  }

  returnToBounds() {
    const maxX = Math.max(0, this.content.width - this.width), maxY = Math.max(0, this.content.height - this.height);
    Object.assign(this, { contentX: Math.min(maxX, Math.max(0, this.property("contentX")!.peek() as number)), contentY: Math.min(maxY, Math.max(0, this.property("contentY")!.peek() as number)) });
  }

  cancelFlick() {
    this.flicker.cancel();
  }

  flick() {}

  resizeContent(width: number, height: number) {
    Object.assign(this, { contentWidth: width, contentHeight: height });
  }

  override componentComplete() {
    super.componentComplete();
    this.effect.evaluate();
  }

  override destroy() {
    this.flicker.stop();
    this.effect.dispose();
    super.destroy();
  }
}
QObject.install(Flickable);
