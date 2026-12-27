import type { ControllersApi, InputLayout, InputMapping, InputState, ManagedControllerDevice, MappingScope, ProjectionMode, ResolvedInputMapping } from "./polymer";
import { errorMessage } from "./format";

const THRESHOLD = 0.6;
const IDLE_MS = 10000;
const ARM_MS = 150;

const TILT = 5;
const TURN = 2;

const MOTION_LABELS: Readonly<Record<string, string>> = {
  "analog.accelerometer.x-": "Tilt left", "analog.accelerometer.x+": "Tilt right",
  "analog.accelerometer.y-": "Tilt backward", "analog.accelerometer.y+": "Tilt forward",
  "analog.accelerometer.z-": "Face down", "analog.accelerometer.z+": "Face up",
  "analog.gyroscope.x-": "Roll left", "analog.gyroscope.x+": "Roll right",
  "analog.gyroscope.y-": "Pitch down", "analog.gyroscope.y+": "Pitch up",
  "analog.gyroscope.z-": "Yaw left", "analog.gyroscope.z+": "Yaw right",
};

export const isMotion = (key: string) => key in MOTION_LABELS;

export const capturePrompt = (key: string, name: string) =>
  isMotion(key) ? `${key.includes("gyroscope") ? "Turn" : "Tilt"} ${name}` : `Press a button or move a stick on ${name}`;

const PAD_LABELS: Readonly<Record<string, string>> = {
  "button.start": "Start", "button.select": "Select", "button.guide": "Guide",
  "button.clickl": "L3", "button.clickr": "R3", "trigger.left": "LT", "trigger.right": "RT",
  "button.l": "L", "button.r": "R", "button.a": "A", "button.b": "B", "button.x": "X", "button.y": "Y",
};

export function sourceLabel(source: string) {
  if (source === "none") return "—";
  if (isMotion(source)) return MOTION_LABELS[source];
  if (source.startsWith("key.")) return source.slice(4).replace(/^(Key|Digit|Numpad)/, "");
  if (source.startsWith("mouse.button.")) return `M${Number(source.slice(13)) + 1}`;
  if (source.startsWith("mouse.")) return source.slice(6).replace(".", " ");
  if (source.startsWith("analog.stick.")) return source.includes(".left.") ? "LS" : "RS";
  if (source.startsWith("directional.")) return "D-pad";
  return PAD_LABELS[source] ?? source;
}

export type InputCaptureOptions = {
  device?: ManagedControllerDevice;
  control?: string;
  ignore?: string;
  target?: EventTarget;
  onCapture(source: string): void;
  onClose(): void;
};

export class InputCapture {
  private readonly armedAt = performance.now() + ARM_MS;
  private readonly idle: ReturnType<typeof setTimeout>;
  private released = false;
  private rest?: InputState["accelerometer"];
  private done = false;

  constructor(private readonly options: InputCaptureOptions) {
    this.idle = setTimeout(() => this.finish(), IDLE_MS);
    if (options.device) {
      this.check(InputCapture.player(options.device));
      window.Polymer.input.addEventListener("input", this.onInput);
    }
    this.target.addEventListener("keydown", this.key as EventListener, true);
    this.target.addEventListener("mousedown", this.mouse as EventListener, true);
  }

  private get target() {
    return this.options.target ?? window;
  }

  static player(device: ManagedControllerDevice) {
    return window.Polymer.controllers.players.find(candidate => candidate.controller?.id === device.id)?.index;
  }

  static padSource(state: InputState, pad: { buttons: readonly string[] }) {
    const bit = pad.buttons.findIndex((_, index) => (state.buttons >>> index) & 1);
    if (bit >= 0) return pad.buttons[bit];
    const axes: readonly [readonly [number, number], string][] = [[state.leftStick, "left"], [state.rightStick, "right"]];
    for (const [[x, y], side] of axes) {
      if (Math.abs(x) > THRESHOLD) return `analog.stick.${side}.x${x > 0 ? "+" : "-"}`;
      if (Math.abs(y) > THRESHOLD) return `analog.stick.${side}.y${y > 0 ? "+" : "-"}`;
    }
    if (state.leftTrigger > THRESHOLD) return "trigger.left";
    if (state.rightTrigger > THRESHOLD) return "trigger.right";
    return undefined;
  }

  static motionSource(state: InputState, control: string, rest: InputState["accelerometer"]) {
    const gyroscope = control.includes("gyroscope");
    const [x, y, z] = gyroscope ? state.gyroscope : state.accelerometer.map((value, index) => value - rest[index]);
    const directions = gyroscope ? { x: -z, y: x, z: -y } : { x, y: -z, z: y };
    const [axis, value] = Object.entries(directions).reduce((most, next) => Math.abs(next[1]) > Math.abs(most[1]) ? next : most);
    if (Math.abs(value) < (gyroscope ? TURN : TILT)) return undefined;
    return `analog.${gyroscope ? "gyroscope" : "accelerometer"}.${axis}${value > 0 ? "+" : "-"}`;
  }

  private finish(source?: string) {
    if (this.done) return;
    this.done = true;
    this.dispose();
    if (source !== undefined) this.options.onCapture(source);
    else this.options.onClose();
  }

  private check(index: number | undefined) {
    const state = index === undefined ? null : window.Polymer.input.get(index);
    if (!state) return;
    const { control } = this.options;
    const source = control && isMotion(control)
      ? InputCapture.motionSource(state, control, this.rest ??= state.accelerometer)
      : InputCapture.padSource(state, window.Polymer.controllers.pad);
    if (!source) this.released = true;
    else if (this.released) this.finish(source);
  }

  private readonly onInput = (event: Event) => {
    const index = InputCapture.player(this.options.device!);
    if (index === undefined || (event as CustomEvent<{ index: number }>).detail.index !== index) return;
    this.check(index);
  };

  private readonly key = (event: KeyboardEvent) => {
    event.preventDefault();
    event.stopImmediatePropagation();
    if (this.options.device || event.repeat || !event.code || performance.now() < this.armedAt) return;
    if (event.code === "Escape") this.finish();
    else this.finish(`key.${event.code}`);
  };

  private readonly mouse = (event: MouseEvent) => {
    if (this.options.device || (this.options.ignore && (event.target as Element | null)?.closest?.(this.options.ignore)) || performance.now() < this.armedAt) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    this.finish(`mouse.button.${event.button}`);
  };

  readonly dispose = () => {
    this.done = true;
    clearTimeout(this.idle);
    window.Polymer.input.removeEventListener("input", this.onInput);
    this.target.removeEventListener("keydown", this.key as EventListener, true);
    this.target.removeEventListener("mousedown", this.mouse as EventListener, true);
  };
}

export class MappingController extends EventTarget {
  mapping: ResolvedInputMapping | undefined;
  error: string | undefined;
  rebind: { keys: readonly string[]; step: number } | undefined;
  private scope?: MappingScope;
  private layout?: InputLayout;
  private revision = 0;
  private busy = false;

  constructor(private readonly controllers: ControllersApi = window.Polymer.controllers) {
    super();
  }

  get customized(): boolean {
    return this.mapping !== undefined && this.mapping.inherited !== "default";
  }

  label(key: string): string {
    return this.layout?.elements.find(element => element.key === key)?.label ?? key;
  }

  select(keys: readonly string[]) {
    this.rebind = { keys, step: 0 };
    this.changed();
  }

  close() {
    this.rebind = undefined;
    this.changed();
  }

  async load(scope: MappingScope, layout: InputLayout | undefined): Promise<void> {
    this.scope = scope;
    this.layout = layout;
    this.mapping = undefined;
    this.error = undefined;
    const current = ++this.revision;
    this.changed();
    if (!layout) return;
    try {
      const resolved = await this.controllers.getMapping(scope, layout.id);
      if (current !== this.revision) return;
      this.mapping = resolved;
      this.changed();
    } catch (reason) {
      if (current !== this.revision) return;
      this.error = errorMessage(reason);
      this.changed();
    }
  }

  write(change: Partial<InputMapping>): Promise<boolean | undefined> {
    const { scope, layout, mapping } = this;
    if (!scope || !layout || !mapping) return Promise.resolve(false);
    return this.apply(this.controllers.setMapping(scope, layout.id, {
      mode: mapping.mode,
      orientation: mapping.orientation,
      overrides: mapping.overrides,
      ...change,
    }));
  }

  setMode(mode: ProjectionMode | null): Promise<boolean | undefined> {
    return this.write({ mode });
  }

  reset(): Promise<boolean | undefined> {
    const { scope, layout } = this;
    if (!scope || !layout) return Promise.resolve(false);
    return this.apply(this.controllers.resetMapping(scope, layout.id));
  }

  restore(mapping: ResolvedInputMapping): Promise<boolean | undefined> {
    if (mapping.inherited === "default") return this.reset();
    return this.write({ mode: mapping.mode, orientation: mapping.orientation, overrides: mapping.overrides });
  }

  async capture(bound: string): Promise<void> {
    const current = this.rebind, mapping = this.mapping;
    if (!current || !mapping || this.busy) return;
    this.busy = true;
    try {
      const ok = await this.write({ overrides: { ...mapping.overrides, [current.keys[current.step]]: bound } });
      if (ok === undefined) return;
      this.rebind = ok && current.step + 1 < current.keys.length ? { keys: current.keys, step: current.step + 1 } : undefined;
      this.changed();
    } finally {
      this.busy = false;
    }
  }

  private async apply(change: Promise<ResolvedInputMapping>): Promise<boolean | undefined> {
    try {
      this.mapping = await change;
      this.error = undefined;
      this.changed();
      return true;
    } catch (reason) {
      const message = errorMessage(reason);
      if (message.startsWith("unknown keyboard code")) return undefined;
      this.error = message;
      this.changed();
      return false;
    }
  }

  private changed() {
    this.dispatchEvent(new Event("change"));
  }
}
