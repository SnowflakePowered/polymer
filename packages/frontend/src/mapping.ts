import type { InputState, ManagedControllerDevice } from "./polymer";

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

/** Whether `key` names a direction of an accelerometer or gyroscope, which only one of the same kind can drive. */
export const isMotion = (key: string) => key in MOTION_LABELS;

/** What to ask of a controller, by name, to capture an input for `key`. */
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
  /** The control to capture an input for. */
  control?: string;
  ignore: string;
  target?: EventTarget;
  onCapture(source: string): void;
  onClose(): void;
};

export class InputCapture {
  private readonly armedAt = performance.now() + ARM_MS;
  private readonly idle: ReturnType<typeof setTimeout>;
  private readonly poll?: ReturnType<typeof setInterval>;
  private released = false;
  private rest?: InputState["accelerometer"];

  constructor(private readonly options: InputCaptureOptions) {
    this.idle = setTimeout(() => options.onClose(), IDLE_MS);
    if (options.device) {
      this.poll = setInterval(this.sample, 30);
      return;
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

  /** The direction a controller is turned in, or was tilted in since `rest`, for a control of that kind. */
  static motionSource(state: InputState, control: string, rest: InputState["accelerometer"]) {
    const gyroscope = control.includes("gyroscope");
    const [x, y, z] = gyroscope ? state.gyroscope : state.accelerometer.map((value, index) => value - rest[index]);
    const directions = gyroscope ? { x: -z, y: x, z: -y } : { x, y: -z, z: y };
    const [axis, value] = Object.entries(directions).reduce((most, next) => Math.abs(next[1]) > Math.abs(most[1]) ? next : most);
    if (Math.abs(value) < (gyroscope ? TURN : TILT)) return undefined;
    return `analog.${gyroscope ? "gyroscope" : "accelerometer"}.${axis}${value > 0 ? "+" : "-"}`;
  }

  private readonly key = (event: KeyboardEvent) => {
    event.preventDefault();
    event.stopImmediatePropagation();
    if (event.repeat || performance.now() < this.armedAt) return;
    if (event.code === "Escape") this.options.onClose();
    else this.options.onCapture(`key.${event.code}`);
  };

  private readonly mouse = (event: MouseEvent) => {
    if ((event.target as Element | null)?.closest?.(this.options.ignore) || performance.now() < this.armedAt) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    this.options.onCapture(`mouse.button.${event.button}`);
  };

  private readonly sample = () => {
    const index = InputCapture.player(this.options.device!);
    const state = index === undefined ? null : window.Polymer.input.get(index);
    if (!state) return;
    const { control } = this.options;
    const source = control && isMotion(control)
      ? InputCapture.motionSource(state, control, this.rest ??= state.accelerometer)
      : InputCapture.padSource(state, window.Polymer.controllers.pad);
    if (!source) this.released = true;
    else if (this.released) this.options.onCapture(source);
  };

  readonly dispose = () => {
    clearTimeout(this.idle);
    clearInterval(this.poll);
    this.target.removeEventListener("keydown", this.key as EventListener, true);
    this.target.removeEventListener("mousedown", this.mouse as EventListener, true);
  };
}
