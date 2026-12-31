import type { ConfigurationLayout, UserConfiguration } from "@polymer-fe/types";
import type { LaunchRequest } from "./emulator";
import type { Job } from "./jobs";

export type ConfigurationPort = {
  index: number;
  layouts: string[];
  selectedLayout: string;
};

export type ConfigurationPortGroup = {
  name: string;
  connected: number;
  ports: ConfigurationPort[];
};

export type EmulatorConfiguration = {
  id: string;
  groups: ConfigurationPortGroup[];
  configuration: ConfigurationLayout | null;
  userConfiguration: UserConfiguration;
};

export type ConfigurationState = Readonly<
  Pick<EmulatorConfiguration, "configuration" | "userConfiguration">
>;

export type PackageConfiguration = {
  addons?: readonly { id: string; depotType: "appupdate" | "appcontent"; version: number; digest: string }[];
  path: string;
  name: string;
  platform: string;
  selectedEmulator: string;
  /** The emulator chosen for this game, or null to follow the platform setting. */
  gameEmulator?: string | null;
  /** The platform's default emulator, or null to use the first candidate. */
  platformEmulator?: string | null;
  candidates: EmulatorConfiguration[];
};

export type PlatformSettings = { emulator: string | null };

export type PlatformConfiguration = {
  platform: string;
  /** Emulator plugins supporting this platform, in default preference order. */
  emulators: string[];
  settings: PlatformSettings;
};

export type ConfigurationSelection = {
  addonSelection?: { update?: number | false; disabledDlc?: string[] };
  initialDiscIndex?: number;
  emulator: string;
  groups: Array<{
    name: string;
    ports: Array<{
      index: number;
      layout: string;
    }>;
  }>;
  storage?: Record<string, string | string[]>;
};

export type GameActive = Readonly<{ owner: string; prepared: boolean }>;
export type EmulatorNotReady = Readonly<{ refresh: string; name: string; notification: Job }>;

export interface ConfigurationApi extends EventTarget {
  addEventListener(type: "gameactive", listener: (event: CustomEvent<GameActive>) => void, options?: AddEventListenerOptions | boolean): void;
  addEventListener(type: "emulatornotready", listener: (event: CustomEvent<EmulatorNotReady>) => void, options?: AddEventListenerOptions | boolean): void;
  addEventListener(type: string, listener: EventListenerOrEventListenerObject | null, options?: AddEventListenerOptions | boolean): void;
  describe(launchableId: string, options?: { emulator?: string }): Promise<PackageConfiguration>;
  configure(
    launchableId: string,
    emulator: string,
    userConfiguration?: UserConfiguration,
  ): Promise<ConfigurationState | null>;
  /** Persists the emulator for a launchable; null follows the platform setting. */
  select(launchableId: string, emulator: string | null): Promise<void>;
  readonly platforms: {
    list(): Promise<PlatformConfiguration[]>;
    update(platform: string, settings: PlatformSettings): Promise<PlatformConfiguration>;
  };
  prepare(launchableId: string, selection: ConfigurationSelection): Promise<unknown>;
  checkLaunch(): void;
  onLaunch(
    launchableId: string | readonly string[],
    selection: ConfigurationSelection,
    onEmulatorNotReady?: (event: CustomEvent<EmulatorNotReady>) => Promise<void>,
    onGameActive?: (event: CustomEvent<GameActive>) => Promise<void>,
  ): Promise<LaunchRequest>;
}
