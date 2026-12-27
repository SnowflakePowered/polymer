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
  /** `[plugin.meta] icon` as a `data:` URL, or `null` when the plugin has none. */
  icon(): Promise<string | null>;
  readonly caches: Readonly<Record<string, PluginCache>>;
  /** Options declared with a `display` name in `[plugin.config]`, with the user's current values. */
  config(): Promise<readonly PluginOption[]>;
  readonly exports: PluginExport;
  /** Starts a refresh job that checks and fetches plugin contents, or returns the one already running. */
  updateContents(): Promise<Job>;
  /** Saves the user's value for an option in the plugin's database. It applies from the plugin's next invocation. */
  configure(key: string, value: unknown): Promise<void>;
}

/** Something a plugin asks for in its `plugin.toml`. */
export type PluginPermission = Readonly<{
  /** `network` and `insecureNetwork` name a host, `insecureNetwork` skipping certificate checks. `pipe` is a glob of local pipe names, `credential` a login the plugin reads, `login` a web origin it asks the user to log in on, and `keyServer` the URL it receives secrets from. */
  kind: "network" | "insecureNetwork" | "pipe" | "credential" | "login" | "keyServer";
  value: string;
}>;

/** A plugin or a resource supplied by a plugin. Use its opaque id for update operations. */
export type PluginPackage = Readonly<{
  kind: "plugin" | "resource";
  owner: string | null;
  category: string | null;
  resourceId: string | null;
  updateAvailable: boolean;
  executable: boolean;
  hasResources: boolean;
  canImport: boolean;
  managed: boolean;
  id: string;
  name: string;
  class: string;
  description: string | null;
  authors: readonly string[];
  homepage: string | null;
  icon: string | null;
  images: readonly string[];
  metadata: unknown;
  /** The `owner/name` repository publishing the plugin, once the index has been fetched. */
  repository: string | null;
  official: boolean;
  /** The newest release this version of Polymer can load. */
  latest: string | null;
  installed: string | null;
  /** The running version, or `null` when the installed one could not be loaded. */
  loaded: string | null;
  /** Loaded from a plugin folder, so Polymer never installs, updates or removes it. */
  external: boolean;
  /** Whether new releases install by themselves. */
  autoUpdate: boolean;
  /** What an update held back from installing by itself asks for that the installed version does not. */
  newPermissions: readonly PluginPermission[];
}>;

/** Fires `change` when a plugin or resource is installed, updated or removed, including in the background, when its automatic updates are turned on or off, and when an update is held back for the permissions it adds. */
export interface PluginPackages extends EventTarget {
  /** Installed items and those published as of the last refresh. */
  list(filter?: { owner?: string; category?: string }): Promise<readonly PluginPackage[]>;
  /** Refreshes plugin repositories and resource catalogs, then lists matching items. */
  refresh(filter?: { owner?: string; category?: string }): Promise<readonly PluginPackage[]>;
  /** Installs the newest compatible release, or updates to it, allowing everything it asks for: show the user `permissions` first. It is used from the plugin's next call, and by themes the next time they load. */
  install(id: string): Promise<void>;
  /** Removes the selected resource or plugin. Plugin settings and saved data are kept. */
  remove(id: string): Promise<void>;
  /** Lists the additional permissions required by a signed local archive or the newest compatible release. */
  permissions(id: string | FileSystemFileHandle): Promise<readonly PluginPermission[]>;
  import(owner: string, source: FileSystemFileHandle | FileSystemDirectoryHandle | { bundled: string }, options?: { replace?: boolean }): Promise<PluginPackage>;
  import(source: FileSystemFileHandle, options?: { replace?: boolean; allow?: readonly PluginPermission[] }): Promise<PluginPackage>;
  /** Installs every available update now, except those that ask for new permissions, and resolves with the updated plugins' IDs. */
  update(): Promise<readonly string[]>;
  /** Chooses whether new releases of a plugin install by themselves, which they do by default. */
  setAutoUpdate(id: string, enabled: boolean): Promise<void>;
}

export interface PluginApi extends EventTarget {
  /** Latest events per runtime source and topic, bounded to 256 entries for late listeners. */
  events(): readonly PluginEvent[];
  get(id: string): Plugin | undefined;
  list(): readonly Plugin[];
  readonly packages: PluginPackages;
  /** Opens the plugin manager over `window`, a window from `window.open`, or the main window. Resolves when it is dismissed. */
  manage(window?: Window | null, owner?: string): Promise<void>;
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
