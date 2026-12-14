import type { Package as PackageData, Digestible } from "@polymer-fe/types";
import type { Job } from "./jobs";

export interface PluginExport {
  /** A picked `FileSystemHandle` among the arguments reaches the plugin as a read-only handle to the same path. */
  (...args: unknown[]): Promise<any>;
  readonly [property: string]: PluginExport;
}

export type PluginOption = Readonly<{
  key: string;
  display: string;
  value: unknown;
  default: unknown;
  /** Allowed values and their labels; empty when any value of the default's type is allowed. */
  choices: readonly Readonly<{ value: unknown; label: string }>[];
}>;

export interface PluginCache {
  readonly key: string;
  readonly label: string;
  /** Bytes currently stored in the cache. */
  size(): Promise<number>;
  /** Deletes everything in the cache. */
  clear(): Promise<void>;
}

export interface Plugin {
  readonly id: string;
  /** `[plugin.meta] name`, or the id when the plugin has none. */
  readonly name: string;
  readonly version: string;
  readonly class: string;
  readonly caches: Readonly<Record<string, PluginCache>>;
  /** Options declared with a `display` name in `[plugin.config]`, with the user's current values. */
  config(): Promise<readonly PluginOption[]>;
  readonly exports: PluginExport;
  /** Starts a refresh job that runs the plugin's onUpdateContents, or returns the one already running. */
  updateContents(): Promise<Job>;
  /** Saves the user's value for an option in the plugin's database. It applies from the plugin's next invocation. */
  configure(key: string, value: unknown): Promise<void>;
}

export interface PluginApi extends EventTarget {
  /** Latest events per runtime source and topic, bounded to 256 entries for late listeners. */
  events(): readonly PluginEvent[];
  get(id: string): Plugin | undefined;
  list(): readonly Plugin[];
  /** Opens the theme picker over `window`, a window from `window.open`, or the main window. Resolves with the chosen theme's plugin ID right before the shell reloads into it, or `null` when dismissed. */
  pickTheme(window?: Window | null): Promise<string | null>;
}

export type PluginEvent<T = unknown> = Readonly<{
  sourceId: number;
  pluginId: string;
  name: string;
  detail: T;
}>;

export interface Package extends PackageData, Digestible {
  readonly binary: Digestible;
  toJSON(): PackageData;
}
