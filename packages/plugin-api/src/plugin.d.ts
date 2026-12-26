/** The caches declared in `[[plugin.caches]]`, by key. */
export const caches: Readonly<Record<string, import("./api.d.ts").PluginCache>>;

/**
 * The plugin's `[plugin.config]` values. Options with a `display` name hold the user's
 * choice, or their `default`; other keys hold their value from the manifest. Values are
 * read when the invocation starts.
 */
export const config: Readonly<Record<string, unknown>>;

/** The plugin's parsed `plugin.toml`. */
export const manifest: Readonly<Record<string, any>>;

/**
 * In-memory store shared by every isolate of the plugin in this process, holding
 * JSON-compatible values. It is not persisted.
 */
export const pluginStorage: import("./api.d.ts").PluginStorage;

/**
 * On Android, the first of the packages in `[emulator.android]` that is installed on the
 * device, from a store or sideloaded; otherwise null. `apk` is its base APK, which a launch
 * mounts and returns as its command in place of a download.
 */
export const installed: Readonly<{
    name: string,
    version: string,
    apk: import("./api.d.ts").FileEntry,
}> | null;

export class EmulatorNotInstalledError extends Error {
    readonly packageName: string;
    constructor(packageName: string, message?: string);
}
