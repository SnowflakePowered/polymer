/**
 * Extract a zip, 7z, or DMG archive from a plugin cache into a cache directory as a
 * job. With `stripRoot`, the contents of a single top-level directory holding every entry
 * are extracted instead of the directory itself.
 */
export const unarchive: (
    file: import("./api.d.ts").PluginCacheFile,
    directory: import("./api.d.ts").PluginCacheDirectory,
    options?: { stripRoot?: boolean },
) => Promise<void>;

export const zipText: (file: import("./api.d.ts").PluginCacheFile, prefix: string) => Promise<Record<string, string>>;
