/** Operating system and architecture of the Polymer host. */
export const osIdentifier: string;

/** Graphics APIs this machine runs and Polymer captures, in preference order. */
export const graphicsApis: readonly import("polymer:api").GraphicsHook[];

/** The Polymer process ID. */
export const pid: number;

/** The machine's battery. `level` runs from 0 to 1 and is null when the system does not report it. */
export type BatteryStatus = Readonly<{ level: number | null; charging: boolean; pluggedIn: boolean }>;

/** The machine's network connection. `strength` is the 0 to 1 signal of a wireless link. */
export type NetworkStatus = Readonly<{
  connected: boolean;
  internet: boolean;
  kind: "wifi" | "ethernet" | "cellular" | "other" | null;
  strength: number | null;
}>;

/** The battery, or null when the machine has none or its state is unknown. */
export function battery(): Promise<BatteryStatus | null>;

/** The network connection, or null when this platform cannot report it. */
export function network(): Promise<NetworkStatus | null>;
