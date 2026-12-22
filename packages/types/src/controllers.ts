export type InputHook = "sdl2" | "sdl3" | "bluetooth-api-win32" | "bluez" | "xinput";
export type ProjectionMode = "name" | "position" | "custom";
export type Orientation = "vertical" | "horizontal";
export type PointerMode = "none" | "relative" | "absoluteDevice" | "absoluteScreen";

export type InputSourceSelector =
  | Readonly<{ kind: "keyboardMouse" }>
  | Readonly<{ kind: "device"; deviceId: string }>;

export type ControllerDevice = Readonly<{
  id: string;
  name: string;
  profile: string | null;
  vendorId: number | null;
  productId: number | null;
  serial: string | null;
  role: "Whole" | "LeftHalf" | "RightHalf";
  capabilities: readonly string[];
}>;

export type ControllerMapping = Readonly<{
  target: Readonly<{ group: string; port: number }>;
  gamepad: number;
  source: InputSourceSelector | null;
  layout: string;
  connected: boolean;
  device?: ControllerDevice;
  mouse: boolean;
  projectionMode: ProjectionMode;
  orientation: Orientation;
  mapping: Readonly<Record<string, string>>;
  pointer: Readonly<{
    source: "none" | "deviceNative" | "hostMouse" | "deviceThenHostMouse";
    mode: PointerMode;
  }>;
}>;

export type ControllerTopology = Readonly<{
  mappings: readonly ControllerMapping[];
}>;
