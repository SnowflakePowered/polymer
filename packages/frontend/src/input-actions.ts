import type { ControllersApi, InputApi } from "./polymer";
import type { Direction, InputAction, NavigationRouter } from "./navigation";
import { android } from "./platform";

const BUTTONS = [
  [0, "activate"], [1, "back"], [2, "details"], [3, "option"], [5, "pause"], [6, "confirm"], [9, "previous"], [10, "next"],
  [11, "up"], [12, "down"], [13, "left"], [14, "right"],
] as const;
const DIRECTIONS: Record<string, Direction> = { ArrowLeft: "left", ArrowRight: "right", ArrowUp: "up", ArrowDown: "down" };
const KEYS: Record<string, InputAction["type"]> = { Enter: "activate", " ": "activate", Escape: "back", Shift: "details", PageUp: "previous", PageDown: "next" };

export class InputActionSource {
  private timers = new Map<string, ReturnType<typeof setTimeout>>();
  private axes = new Map<string, number>();
  private buttons = new Map<number, number>();
  private released = new Map<string, number>();

  constructor(
    private polymer: Readonly<{ input: InputApi; controllers: ControllersApi }>,
    private router: NavigationRouter,
  ) {}

  /** Prompts follow a controller as soon as one is connected, before it is pressed. */
  start() {
    if (this.polymer.controllers.connected.length > 0) this.router.useModality("controller");
    this.polymer.controllers.addEventListener("controllerconnected", this.connected);
    this.polymer.controllers.addEventListener("controllerdisconnected", this.clear);
    this.polymer.controllers.addEventListener("playerchange", this.clear);
    this.polymer.input.addEventListener("input", this.input);
    window.addEventListener("keydown", this.keyboard);
    window.addEventListener("keyup", this.keyup, true);
    window.addEventListener("blur", this.clear);
    document.addEventListener("focusin", this.router.focusChanged);
    if (android) document.addEventListener("click", this.router.fieldClicked);
  }

  dispose() {
    this.clear();
    this.polymer.controllers.removeEventListener("controllerdisconnected", this.clear);
    this.polymer.controllers.removeEventListener("playerchange", this.clear);
    this.polymer.controllers.removeEventListener("controllerconnected", this.connected);
    this.polymer.input.removeEventListener("input", this.input);
    window.removeEventListener("keydown", this.keyboard);
    window.removeEventListener("keyup", this.keyup, true);
    window.removeEventListener("blur", this.clear);
    document.removeEventListener("focusin", this.router.focusChanged);
    if (android) document.removeEventListener("click", this.router.fieldClicked);
  }

  private readonly connected = () => this.router.useModality("controller");

  private readonly clear = (event?: Event) => {
    if (event?.type === "blur" && event.composedPath()[0] instanceof Element) return;
    for (const timer of this.timers.values()) clearTimeout(timer);
    this.timers.clear();
  };

  private stop(key: string) {
    clearTimeout(this.timers.get(key));
    this.timers.delete(key);
  }

  private emit(key: string, action: InputAction) {
    const scope = action.type === "move" ? this.router.navigationScope : undefined;
    const controller = action.origin === "controller" ? scope?.controller : undefined;
    const root = controller?.repeatRoot() ?? scope?.root;
    this.router.dispatch(action);
    if (!root || !action.event.defaultPrevented) return;
    this.stop(key);
    const started = performance.now();
    let count = 0;
    const repeat = () => {
      const active = this.router.navigationScope;
      if (!root.isConnected || root !== (controller ? active?.controller?.repeatRoot() : active?.root)) return this.stop(key);
      this.router.dispatch({ ...action, event: new Event("direction-repeat", { cancelable: true }) });
      const delay = controller ? controller.repeatDelay(++count) : performance.now() - started < 1000 ? 85 : 50;
      if (this.timers.has(key)) this.timers.set(key, setTimeout(repeat, delay));
    };
    this.timers.set(key, setTimeout(repeat, controller?.repeatDelay(0) ?? 320));
  }

  private readonly input = (event: Event) => {
    const index = (event as CustomEvent<{ index: number }>).detail.index;
    const state = this.polymer.input.get(index);
    if (!state) { this.clear(); return; }
    const controller = this.polymer.controllers.players.find(player => player.index === index)?.controller;
    const sourceId = controller?.id ?? null;
    const retroid = android && controller?.vendorId === 0x2022 && controller.productId === 0x3001 && controller.name === "Retroid Pocket Controller";
    const previous = this.buttons.get(index) ?? 0;
    this.buttons.set(index, state.buttons);
    for (const [button, name] of BUTTONS) {
      const bit = retroid && button < 4 ? button ^ 1 : button;
      const key = `${index}:button:${bit}`, pressed = !!(state.buttons & (1 << bit));
      if (!pressed) { this.stop(key); if (previous & (1 << bit)) this.released.set(key, performance.now()); continue; }
      if (previous & (1 << bit) || performance.now() - (this.released.get(key) ?? -Infinity) < 50) continue;
      const moving = bit >= 11;
      this.emit(key, { type: moving ? "move" : name as InputAction["type"], direction: moving ? name as Direction : undefined, origin: "controller", sourceId, event: new Event("controller-action", { cancelable: true }) });
    }
    const threshold = this.router.navigationScope?.controller?.dominantAxisThreshold;
    [state.leftStick, state.rightStick].forEach((stick, stickIndex) => stick.forEach((value, axis) => {
      const key = `${index}:stick:${stickIndex}:${axis}`, prior = this.axes.get(key) ?? 0;
      const magnitude = Math.abs(value);
      const direction = threshold === undefined
        ? magnitude >= 12000 ? Math.sign(value) : magnitude < 8000 ? 0 : prior
        : magnitude >= threshold && magnitude > Math.abs(stick[1 - axis]) ? Math.sign(value) : 0;
      if (direction === prior) return;
      this.axes.set(key, direction);
      this.stop(key);
      if (!direction) return;
      const moved: Direction = axis === 0 ? direction < 0 ? "left" : "right" : direction < 0 ? "up" : "down";
      this.emit(key, { type: "move", direction: moved, origin: "controller", sourceId, stick: stickIndex ? "right" : "left", event: new Event("controller-action", { cancelable: true }) });
    }));
  };

  private readonly keyup = (event: KeyboardEvent) => this.stop(event.key);

  private readonly keyboard = (event: KeyboardEvent) => {
    if (event.defaultPrevented || event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return;
    const target = event.target;
    if (event.key !== "Escape" && target instanceof Element && target.closest("input:not([type='checkbox']), textarea, select, [contenteditable='true']")) return;
    if (event.repeat) {
      if (this.timers.has(event.key)) event.preventDefault();
      return;
    }
    const type = DIRECTIONS[event.key] ? "move" : KEYS[event.key];
    if (type) this.emit(event.key, { type, direction: DIRECTIONS[event.key], origin: "keyboard", sourceId: null, event });
  };
}
