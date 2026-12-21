import { QObject } from "../engine/object";
import { Item } from "./item";

const BUTTONS = [1, 4, 2];

type MouseInfo = { x: number; y: number; button: number; buttons: number; modifiers: number; accepted: boolean; wasHeld: boolean };

/** QtQuick `MouseArea`, driven by the shell's DOM pointer events on the item's node. */
export class MouseArea extends Item {
  static override readonly properties: typeof QObject.properties = { hoverEnabled: { type: "bool" }, containsMouse: { type: "bool" }, pressed: { type: "bool" }, acceptedButtons: { type: "int", value: 1 }, cursorShape: { type: "int" }, preventStealing: { type: "bool" }, propagateComposedEvents: { type: "bool" }, mouseX: { type: "real" }, mouseY: { type: "real" }, containsPress: { type: "bool" }, pressAndHoldInterval: { type: "int", value: 800 }, pressedButtons: { type: "int" }, drag: { type: "var", value: null } };
  static override readonly signals: typeof QObject.signals = { clicked: ["mouse"], doubleClicked: ["mouse"], pressAndHold: ["mouse"], entered: [], exited: [], positionChanged: ["mouse"], wheel: ["wheel"], pressed: ["mouse"], released: ["mouse"], canceled: [] };
  private holdTimer = 0;
  private held = false;

  constructor() {
    super();
    const listen = (type: string, handler: (event: PointerEvent & WheelEvent) => boolean) => this.node.addEventListener(type, event => {
      if (this.enabled && handler(event as PointerEvent & WheelEvent)) event.stopPropagation();
    });
    listen("pointerdown", event => this.press(event));
    listen("pointerup", event => this.release(event));
    listen("pointermove", event => this.move(event));
    listen("click", event => this.button(event) && this.emit("clicked", event));
    listen("dblclick", event => this.button(event) && this.emit("doubleClicked", event));
    listen("pointerenter", () => this.hover(true));
    listen("pointerleave", () => this.hover(false));
    listen("pointercancel", () => this.cancel());
    listen("wheel", event => this.scroll(event));
  }

  private mouse(event: MouseEvent): MouseInfo {
    const bounds = this.node.getBoundingClientRect();
    const modifiers = (event.shiftKey ? 0x02000000 : 0) | (event.ctrlKey ? 0x04000000 : 0) | (event.altKey ? 0x08000000 : 0);
    return { x: event.clientX - bounds.x, y: event.clientY - bounds.y, button: BUTTONS[event.button] ?? 0, buttons: event.buttons, modifiers, accepted: true, wasHeld: this.held };
  }

  private button(event: MouseEvent) {
    return ((BUTTONS[event.button] ?? 0) & this.read<number>("acceptedButtons")) !== 0;
  }

  private emit(signal: string, event: MouseEvent) {
    const mouse = this.mouse(event);
    this.signal(signal)!.emit(mouse);
    return mouse.accepted && !this.read<boolean>("propagateComposedEvents");
  }

  private track(event: MouseEvent) {
    const { x, y } = this.mouse(event);
    this.property("mouseX")!.store(x);
    this.property("mouseY")!.store(y);
  }

  private press(event: PointerEvent) {
    if (!this.button(event)) return false;
    this.track(event);
    this.held = false;
    Object.assign(this, { pressed: true, containsPress: true, pressedButtons: event.buttons });
    clearTimeout(this.holdTimer);
    this.holdTimer = setTimeout(() => {
      this.held = true;
      this.emit("pressAndHold", event);
    }, this.read<number>("pressAndHoldInterval"));
    const mouse = this.mouse(event);
    this.signal("pressed")!.emit(mouse);
    if (mouse.accepted) this.node.setPointerCapture?.(event.pointerId);
    return mouse.accepted;
  }

  private release(event: PointerEvent) {
    if (!this.read<boolean>("pressed")) return false;
    clearTimeout(this.holdTimer);
    this.track(event);
    Object.assign(this, { pressed: false, containsPress: false, pressedButtons: 0 });
    this.node.releasePointerCapture?.(event.pointerId);
    return this.emit("released", event);
  }

  private move(event: PointerEvent) {
    if (!this.read<boolean>("pressed") && !this.read<boolean>("hoverEnabled")) return false;
    this.track(event);
    return this.emit("positionChanged", event);
  }

  private hover(inside: boolean) {
    if (!this.read<boolean>("hoverEnabled")) return false;
    this.property("containsMouse")!.store(inside);
    this.signal(inside ? "entered" : "exited")!.emit();
    return false;
  }

  private cancel() {
    clearTimeout(this.holdTimer);
    Object.assign(this, { pressed: false, containsPress: false });
    this.signal("canceled")!.emit();
    return false;
  }

  private scroll(event: WheelEvent) {
    const scale = event.deltaMode === 1 ? 40 : 1, info = this.mouse(event);
    const wheel = { ...info, angleDelta: { x: -event.deltaX * scale * 1.2, y: -event.deltaY * scale * 1.2 }, pixelDelta: { x: -event.deltaX * scale, y: -event.deltaY * scale }, accepted: this.signal("wheel")!.connected };
    this.signal("wheel")!.emit(wheel);
    return wheel.accepted;
  }

  protected override paint() {
    super.paint();
    this.css("pointer-events", this.enabled ? "auto" : "none");
  }

  override destroy() {
    clearTimeout(this.holdTimer);
    super.destroy();
  }
}
QObject.install(MouseArea);

/** Shared base of Qt Quick pointer handlers: listens on its parent item's node, and targets that item unless told otherwise. */
export abstract class PointerHandler extends QObject {
  static override readonly properties: typeof QObject.properties = {
    enabled: { type: "bool", value: true }, target: { type: "var" }, parent: { type: "var", value: null }, margin: { type: "real" }, cursorShape: { type: "int" },
    acceptedDevices: { type: "int", value: 0xff }, acceptedModifiers: { type: "int", value: -1 }, acceptedPointerTypes: { type: "int", value: 0xff },
    acceptedButtons: { type: "int", value: 1 }, grabPermissions: { type: "int" }, blocking: { type: "bool" },
  };

  attachHandler(item: Item) {
    this.property("parent")!.store(item);
    if (this.property("target")!.peek() === undefined) this.property("target")!.store(item);
    item.node.style.setProperty("pointer-events", "auto");
    const listen = (type: string, handler: (event: PointerEvent) => void) => item.node.addEventListener(type, event => {
      if (this.property("enabled")!.peek()) handler(event as PointerEvent);
    });
    this.listen(item, listen);
  }

  protected point(item: Item, event: PointerEvent) {
    const bounds = item.node.getBoundingClientRect();
    return { position: { x: event.clientX - bounds.x, y: event.clientY - bounds.y }, scenePosition: { x: event.clientX, y: event.clientY } };
  }

  protected abstract listen(item: Item, listen: (type: string, handler: (event: PointerEvent) => void) => void): void;
}

/** QtQuick `HoverHandler`: reports whether the pointer is over its parent item. */
export class HoverHandler extends PointerHandler {
  static override readonly properties: typeof QObject.properties = { hovered: { type: "bool" }, point: { type: "var" } };

  protected listen(item: Item, listen: (type: string, handler: (event: PointerEvent) => void) => void) {
    const track = (hovered: boolean) => (event: PointerEvent) => {
      this.property("point")!.store(this.point(item, event));
      this.property("hovered")!.set(hovered);
    };
    listen("pointerenter", track(true));
    listen("pointermove", track(true));
    listen("pointerleave", track(false));
  }
}
QObject.install(HoverHandler);

type Press = { x: number; y: number; time: number };

/** QtQuick `TapHandler`: emits `tapped` when a press is released without dragging, per its `gesturePolicy`. */
export class TapHandler extends PointerHandler {
  static override readonly properties: typeof QObject.properties = {
    pressed: { type: "bool" }, tapCount: { type: "int" }, timeHeld: { type: "real", value: -1 }, gesturePolicy: { type: "int" },
    longPressThreshold: { type: "real", value: 0.8 }, point: { type: "var" },
  };
  static override readonly signals: typeof QObject.signals = {
    tapped: ["eventPoint", "button"], singleTapped: ["eventPoint", "button"], doubleTapped: ["eventPoint", "button"], longPressed: [], canceled: ["point"],
  };
  static override readonly enums: typeof QObject.enums = { DragThreshold: 0, WithinBounds: 1, ReleaseWithinBounds: 2 };
  private press: Press | null = null;
  private last: Press | null = null;
  private held = false;
  private timer = 0;

  protected listen(item: Item, listen: (type: string, handler: (event: PointerEvent) => void) => void) {
    listen("pointerdown", event => {
      this.press = { x: event.clientX, y: event.clientY, time: performance.now() };
      this.held = false;
      this.property("point")!.store(this.point(item, event));
      this.property("pressed")!.set(true);
      item.node.setPointerCapture?.(event.pointerId);
      clearTimeout(this.timer);
      this.timer = setTimeout(() => {
        this.held = true;
        this.signal("longPressed")!.emit();
      }, this.property("longPressThreshold")!.peek() as number * 1000) as unknown as number;
    });
    listen("pointermove", event => {
      if (this.press && !this.qualifies(item, event)) this.cancel(item, event);
    });
    listen("pointerup", event => this.release(item, event));
    listen("pointercancel", event => this.cancel(item, event));
  }

  private qualifies(item: Item, event: PointerEvent) {
    const policy = this.property("gesturePolicy")!.peek(), { position } = this.point(item, event);
    if (policy === 0) return Math.hypot(event.clientX - this.press!.x, event.clientY - this.press!.y) <= 10;
    return policy === 1 || position.x >= 0 && position.y >= 0 && position.x <= item.width && position.y <= item.height;
  }

  private release(item: Item, event: PointerEvent) {
    if (!this.press) return;
    const press = this.press, point = this.point(item, event), tapped = !this.held && this.qualifies(item, event);
    this.end(item, event);
    if (!tapped) return;
    const repeat = this.last && press.time - this.last.time < 300 && Math.hypot(press.x - this.last.x, press.y - this.last.y) <= 10;
    this.last = press;
    this.property("tapCount")!.set(repeat ? this.property("tapCount")!.peek() as number + 1 : 1);
    this.signal("tapped")!.emit(point, 1);
    const count = this.property("tapCount")!.peek();
    if (count === 1 || count === 2) this.signal(count === 1 ? "singleTapped" : "doubleTapped")!.emit(point, 1);
  }

  private cancel(item: Item, event: PointerEvent) {
    if (!this.press) return;
    this.end(item, event);
    this.signal("canceled")!.emit(this.point(item, event));
  }

  private end(item: Item, event: PointerEvent) {
    clearTimeout(this.timer);
    this.press = null;
    item.node.releasePointerCapture?.(event.pointerId);
    this.property("pressed")!.set(false);
  }
}
QObject.install(TapHandler);

type Axis = { enabled: boolean; minimum: number; maximum: number };
type Drag = { x: number; y: number; local: { x: number; y: number }; targetX: number; targetY: number };

/** QtQuick `DragHandler`: becomes `active` once the pointer moves past `dragThreshold`, and moves its `target` with it. */
export class DragHandler extends PointerHandler {
  static override readonly properties: typeof QObject.properties = {
    active: { type: "bool" }, dragThreshold: { type: "int", value: 10 }, translation: { type: "var", value: { x: 0, y: 0 } }, centroid: { type: "var", value: null },
    xAxis: { type: "var", value: { enabled: true, minimum: -Infinity, maximum: Infinity } }, yAxis: { type: "var", value: { enabled: true, minimum: -Infinity, maximum: Infinity } },
    snapMode: { type: "int" },
  };
  private drag: Drag | null = null;

  protected listen(item: Item, listen: (type: string, handler: (event: PointerEvent) => void) => void) {
    listen("pointerdown", event => {
      const target = this.property("target")!.peek();
      this.drag = { x: event.clientX, y: event.clientY, local: this.point(item, event).position, targetX: target instanceof Item ? target.x : 0, targetY: target instanceof Item ? target.y : 0 };
      this.track(item, event);
      item.node.setPointerCapture?.(event.pointerId);
    });
    listen("pointermove", event => this.move(item, event));
    listen("pointerup", event => this.finish(item, event));
    listen("pointercancel", event => this.finish(item, event));
  }

  private track(item: Item, event: PointerEvent) {
    const point = this.point(item, event), drag = this.drag!;
    this.property("centroid")!.store({ ...point, pressPosition: drag.local, scenePressPosition: { x: drag.x, y: drag.y } });
  }

  private move(item: Item, event: PointerEvent) {
    if (!this.drag) return;
    this.track(item, event);
    const dx = event.clientX - this.drag.x, dy = event.clientY - this.drag.y;
    if (!this.property("active")!.peek() && Math.hypot(dx, dy) > (this.property("dragThreshold")!.peek() as number)) this.property("active")!.set(true);
    if (!this.property("active")!.peek()) return;
    this.property("translation")!.set({ x: dx, y: dy });
    const target = this.property("target")!.peek(), xAxis = this.property("xAxis")!.peek() as Axis, yAxis = this.property("yAxis")!.peek() as Axis;
    if (!(target instanceof Item)) return;
    if (xAxis.enabled) target.x = Math.min(xAxis.maximum, Math.max(xAxis.minimum, this.drag.targetX + dx));
    if (yAxis.enabled) target.y = Math.min(yAxis.maximum, Math.max(yAxis.minimum, this.drag.targetY + dy));
  }

  private finish(item: Item, event: PointerEvent) {
    if (!this.drag) return;
    this.track(item, event);
    this.drag = null;
    item.node.releasePointerCapture?.(event.pointerId);
    this.property("active")!.set(false);
  }
}
QObject.install(DragHandler);
