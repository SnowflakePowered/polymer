import type { GraphicsHook } from "@polymer-fe/types";

/** The machine's battery. `level` runs from 0 to 1 and is null when the system does not report it. */
export type BatteryStatus = Readonly<{ level: number | null; charging: boolean; pluggedIn: boolean }>;

/** The machine's network connection. `strength` is the 0 to 1 signal of a wireless link. */
export type NetworkStatus = Readonly<{
  connected: boolean;
  internet: boolean;
  kind: "wifi" | "ethernet" | "cellular" | "other" | null;
  strength: number | null;
}>;

/** The Polymer host's process and machine, mirroring the `polymer:sys` plugin module. */
export interface SystemApi extends EventTarget {
  get brightness(): number | null;
  set brightness(value: number);
  get volume(): number | null;
  set volume(value: number);
  addEventListener(type: "systembatterychanged", listener: (event: CustomEvent<BatteryStatus | null>) => void, options?: AddEventListenerOptions | boolean): void;
  addEventListener(type: "systemnetworkchanged", listener: (event: CustomEvent<NetworkStatus | null>) => void, options?: AddEventListenerOptions | boolean): void;
  addEventListener(type: "systembrightnesschanged" | "systemvolumechanged", listener: (event: CustomEvent<number | null>) => void, options?: AddEventListenerOptions | boolean): void;
  addEventListener(type: string, listener: EventListenerOrEventListenerObject | null, options?: AddEventListenerOptions | boolean): void;
  readonly osIdentifier: string;
  readonly graphicsApis: readonly GraphicsHook[];
  readonly pid: number;
  /** The battery, or null when the machine has none or its state is unknown. */
  battery(): Promise<BatteryStatus | null>;
  /** The network connection, or null when this platform cannot report it. */
  network(): Promise<NetworkStatus | null>;
  /** Exits Polymer, closing any running game first. */
  quit(): Promise<void>;
}
