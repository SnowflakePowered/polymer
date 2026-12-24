import type { ControllerDevice, InputSourceSelector, Orientation, ProjectionMode } from "@polymer-fe/types";

export type InputCalibration = Readonly<{
  sticks?: readonly (Readonly<{
    center: readonly [number, number];
    min: readonly [number, number];
    max: readonly [number, number];
    deadZone: number;
    outerDeadZone: number;
  }> | null)[];
  triggers?: readonly (Readonly<{ min: number; max: number; deadZone: number }> | null)[];
  motion?: Readonly<{
    accelerometerBias: readonly [number, number, number];
    accelerometerScale: readonly [number, number, number];
    gyroscopeBias: readonly [number, number, number];
    gyroscopeScale: readonly [number, number, number];
  }>;
  pointer?: Readonly<{
    sensorBar: "above" | "below";
    sensitivity: 1 | 2 | 3 | 4 | 5;
    mode: "basic" | "extended" | "full";
  }>;
}>;

export type InputState = Readonly<{
  buttons: number;
  leftStick: readonly [number, number];
  rightStick: readonly [number, number];
  leftTrigger: number;
  rightTrigger: number;
  accelerometer: readonly [number, number, number];
  gyroscope: readonly [number, number, number];
  orientation: readonly [number, number, number, number] | null;
  pointer: Readonly<{ position: readonly [number, number]; delta: readonly [number, number]; flags: number; kind: string }>;
  battery: Readonly<{ level: number; charging: boolean }>;
}>;

export interface InputCalibrationCapture {
  readonly progress: number;
  finish(): InputCalibration;
  cancel(): void;
}

export interface InputApi extends EventTarget {
  get(index: number): InputState | null;
}

export type ManagedControllerDevice = ControllerDevice & Readonly<{
  index: number | null;
  connected: boolean;
  battery: Readonly<{ level: number | null; charging: boolean }> | null;
  pairing?: boolean;
}>;

export type ControllerPlayer = {
  readonly index: number;
  readonly controller: ManagedControllerDevice | null;
};

export type InputLayout = Readonly<{
  id: string;
  name: string;
  consoles: readonly string[];
  horizontal: boolean;
  elements: readonly Readonly<{ id: string; key: string; label: string; kind: string }>[];
}>;

export type MappingScope =
  | Readonly<{ kind: "source"; source: InputSourceSelector }>
  | Readonly<{ kind: "game"; launchable: string; group: string; port: number; source?: InputSourceSelector }>;

/** `null` mode or orientation inherits: from the device at source scope (defaulting to Name and vertical), from the source profile at game scope. */
export type InputMapping = Readonly<{
  mode?: ProjectionMode | null;
  orientation?: Orientation | null;
  /** Layout target to source expression, or `none`. A source is a standard pad key (`button.a`), `key.<KeyboardEvent.code>`, `mouse.button.<n>`, `mouse.delta.<x|y>` or `mouse.position.<x|y>`. */
  overrides: Readonly<Record<string, string>>;
}>;

/** At game scope, `bindings` is resolved against the default source profile; the device is unknown before launch. */
export type ResolvedInputMapping = InputMapping & Readonly<{
  bindings: Readonly<Record<string, string>>;
  inherited: "game" | "device" | "type" | "default";
}>;

export type Availability = "unknown" | "available" | "unavailable";

export type BluetoothAdapter = Readonly<{
  transport: "ble" | "edr";
  name: string;
  scanning: boolean;
}>;

export interface ConnectionSession extends EventTarget {
  readonly id: string;
  readonly active: boolean;
  readonly discovery: Readonly<{ active: boolean }>;
  readonly candidates: readonly ManagedControllerDevice[];
  readonly players: readonly ControllerPlayer[];
  readonly joinRequests: readonly ManagedControllerDevice[];
  connect(id: string): Promise<void>;
  join(source: InputSourceSelector, target: Readonly<{ index: number; group?: string | null }>): Promise<void>;
  commit(): Promise<void>;
}

export interface ControllersApi extends EventTarget {
  readonly availability: Readonly<{
    ble: Availability;
    edr: Availability;
    keyboardMouse: Availability;
  }>;
  /** Bluetooth adapters that came up, with whether each is scanning. */
  readonly bluetoothAdapters: readonly BluetoothAdapter[];
  readonly devices: readonly ManagedControllerDevice[];
  readonly connected: readonly ManagedControllerDevice[];
  readonly players: readonly ControllerPlayer[];
  readonly layouts: readonly InputLayout[];
  /** Standard pad sources. `buttons[i]` is the source for bit `i` of `InputState.buttons`. */
  readonly pad: Readonly<{ buttons: readonly string[]; axes: readonly string[] }>;
  readonly activeConnectionSession: ConnectionSession | null;
  startConnectionSession(): Promise<ConnectionSession>;
  rumble(index: number, options: Readonly<{ lowFrequency: number; highFrequency: number; durationMs: number }>): void;
  recenter(index: number): void;
  calibrate(deviceId: string, calibration: InputCalibration): InputCalibration;
  getCalibration(deviceId: string): InputCalibration;
  resetCalibration(deviceId: string): InputCalibration;
  beginCalibration(deviceId: string, kind: "stickCenter" | "stickRange" | "triggerRange" | "motionBias"): InputCalibrationCapture;
  configurePointer(deviceId: string, pointer: NonNullable<InputCalibration["pointer"]>): InputCalibration;
  disconnect(id: string): Promise<void>;
  forget(id: string): Promise<void>;
  getMapping(scope: MappingScope, layoutId: string): Promise<ResolvedInputMapping>;
  setMapping(scope: MappingScope, layoutId: string, mapping: InputMapping): Promise<ResolvedInputMapping>;
  resetMapping(scope: MappingScope, layoutId: string): Promise<ResolvedInputMapping>;
}
