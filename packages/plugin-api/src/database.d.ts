/** Opens an independent connection. Cache files default to read-only; the
 * plugin's persistent database (no file argument) defaults to writable.
 * Set readOnly: false to create or update a database within a declared cache.
 * A FileSystemFileHandle the plugin was handed is opened in place and is always read-only.
 */
export const connect: (
    file?: import("polymer:api").PluginCacheFile | FileSystemFileHandle,
    options?: { readOnly?: boolean },
) => Promise<import("polymer:api").PluginDatabase>;
