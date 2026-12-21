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

/** QtQuick `HoverHandler`: reports whether the pointer is over its parent item. */
export class HoverHandler extends QObject {
  static override readonly properties: typeof QObject.properties = {
    enabled: { type: "bool", value: true }, hovered: { type: "bool" }, point: { type: "var" }, cursorShape: { type: "int" }, acceptedDevices: { type: "int", value: 0xff },
    acceptedModifiers: { type: "int", value: -1 }, acceptedPointerTypes: { type: "int", value: 0xff }, margin: { type: "real" }, target: { type: "var", value: null },
    parent: { type: "var", value: null }, blocking: { type: "bool" },
  };

  attachHandler(item: Item) {
    this.property("parent")!.store(item);
    this.property("target")!.store(item);
    item.node.style.setProperty("pointer-events", "auto");
    const track = (hovered: boolean) => (event: PointerEvent) => {
      if (!this.property("enabled")!.peek()) return;
      this.property("point")!.store({ position: { x: event.offsetX, y: event.offsetY }, scenePosition: { x: event.clientX, y: event.clientY } });
      this.property("hovered")!.set(hovered);
    };
    item.node.addEventListener("pointerenter", track(true) as EventListener);
    item.node.addEventListener("pointermove", track(true) as EventListener);
    item.node.addEventListener("pointerleave", track(false) as EventListener);
  }
}
QObject.install(HoverHandler);
