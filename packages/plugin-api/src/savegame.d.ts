/**
 * Save codecs a plugin ships for its emulator's save layouts. A plugin mounts storage with a codec
 * module's default export as `format`; the module also runs in an isolate without host APIs, so it
 * may import only other pure modules from its own package.
 */
export type Playstation2File = { name: string, dirent: Uint8Array, data: Uint8Array };

/** A PlayStation 2 save. Its `context` carries the card's `superblock`, which `split` must return. */
export type Playstation2Save = { name: string, dirent: Uint8Array, files: Playstation2File[] };

/** A GameCube save: one GCI file, named by the host so names stay unique on the card. */
export type GameCubeSave = { name: string, gci: Uint8Array };

export type BatteryPart = "save.bin" | "rtc.bin" | "ares.rtc";

/**
 * A battery save, built into exactly one file. Its `context` carries the stored parts. Parts `split`
 * leaves out keep their stored bytes, and battery saves are never deleted.
 */
export type BatterySave = { name: string, parts: Partial<Record<BatteryPart, Uint8Array>> };

/** The default export of a folder codec module, for the save shape of its platform. */
export type FolderCodec<Save> = {
    /** Renaming an entry to a name with this prefix deletes it. */
    deletedPrefix?: string,
    /** Renaming an entry to a name with this suffix deletes it. */
    deletedSuffix?: string,
    build(input: { context: Readonly<Record<string, Uint8Array>>, saves: readonly Save[] }): Record<string, Uint8Array>,
    /**
     * Lists every save in the folder; `save: null` keeps the stored save. Returning null leaves every
     * stored save untouched. `context` is the context `build` was given.
     */
    split(input: { files: Readonly<Record<string, Uint8Array>>, context: Readonly<Record<string, Uint8Array>> }): {
        context?: Record<string, Uint8Array>,
        entries: { name: string, save: Save | null }[],
    } | null,
};

export type DirectoryCodec = {
    directories(input: {
        context: Readonly<Record<string, string>>,
        saves: Readonly<Record<string, string>>,
    }): Record<string, string>,
};
