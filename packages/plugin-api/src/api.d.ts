/** Host API types. Shared configuration references are declaration-only. */
export type DigestAlgorithm = import("@polymer-fe/types").DigestAlgorithm;
export type Digestible = import("@polymer-fe/types").Digestible;
export type PromptRequest = import("./hook.d.ts").PromptRequest;
export type PromptReply = import("./hook.d.ts").PromptReply;
/** Shared host-owned values exposed to emulator plugins. */
export type Storage = Readonly<{
    kind: "storage",
}>;

/** Host-provided storage for a ROM-adjacent battery save file. */
export type BatteryStorage = Readonly<{ battery?: Storage }>;

export type DirectoryEntry = Readonly<{
    name: string,
    kind: "directory",
    [Symbol.asyncIterator](): AsyncIterator<DirEntry>,
    remove(name: string): Promise<void>,
}>;

export type FileEntry = Digestible & Readonly<{
    name: string,
    kind: "file",
    bytes(): Promise<Uint8Array>,
    text(): Promise<string>,
}>;

export type DirEntry = DirectoryEntry | FileEntry;
export type DirectoryResource = DirectoryEntry;
export type ReadonlyDirectory = Readonly<{
    name: string;
    kind: "directory";
    [Symbol.asyncIterator](): AsyncIterator<ReadonlyDirectory | FileEntry>;
}>;

export type PluginStorage = Readonly<{
    getItem<T = unknown>(key: string): T | null,
    setItem(key: string, value: unknown): void,
}>;

export type OnListPlatforms = () => readonly string[] | Promise<readonly string[]>;
export type Resource = Readonly<{
    id: string;
    version: string;
    label: string;
    category: string;
    description?: string;
    authors?: readonly string[];
    homepage?: string;
    /** Addresses of screenshots, over HTTPS on hosts in `allowed-hosts`. */
    images?: readonly string[];
    metadata?: unknown;
    executable?: boolean;
    managed?: boolean;
}>;
export type OnListResources = () => AsyncIterable<Resource>;
export type ResourceImportContext = Readonly<{ name: string; directory: PluginCacheDirectory }>;
export type OnImportResource = (source: FileSystemDirectoryHandle, context: ResourceImportContext) => Promise<Resource & { managed: false }>;
export type ContentUpdate<T = unknown> = Readonly<{
    kind: "contents";
    id: string;
    label: string;
    version: string;
    source: T;
    byteLength?: number;
}>;
export type ResourceUpdate<T = unknown> = Resource & Readonly<{
    kind: "resource";
    source: T;
    byteLength?: number;
    updateAvailable?: boolean;
}>;
export type UpdateQuery = TitleUpdateQuery | { kind: "contents" } | { kind: "resource"; installed: readonly Resource[] };
export type UpdateCandidate = TitleUpdate | ContentUpdate | ResourceUpdate;
export type CheckUpdates<Q extends UpdateQuery = UpdateQuery, C extends UpdateCandidate = UpdateCandidate> =
    (query: Q, context: Q extends TitleUpdateQuery ? UpdateContext & { device: PlatformDevice } : {}) => AsyncIterable<C>;
export type FetchUpdate<C extends UpdateCandidate = UpdateCandidate> =
    (candidate: C, context: C extends TitleUpdate ? UpdateContext : C extends ResourceUpdate ? { directory: PluginCacheDirectory } : {}) =>
    Promise<C extends TitleUpdate ? PluginCacheFile | PluginCacheDirectory : void>;

/**
 * Metadata another frontend kept for a file. `user.favorite`, `user.hidden`, `user.rating` and
 * `user.category.<slug>` (the category's display name) apply unless the user already set them,
 * `play.count`, `play.time` (seconds) and `play.last` (milliseconds since the Unix epoch) add to
 * what Polymer recorded, and `meta.*` keys become candidates beside scraped values.
 */
export type MigratedMetadata = Readonly<Record<string, string | number | boolean>>;
/** Where another frontend's games are. Relative paths are relative to the folder the user picked. */
export type Discovery = Readonly<{
    /** Folders the frontend watched; each becomes a library source. */
    folders: readonly string[],
    /** Files the frontend kept, imported unless a folder above covers them. */
    files: readonly Readonly<{ path: string, metadata?: MigratedMetadata }>[],
}>;
/** A migration plugin's export, given the other frontend's folder the user picked. */
export type OnDiscover = (root: FileSystemDirectoryHandle) => Discovery | Promise<Discovery>;
export type OnPluginLoad = () => void | boolean | Promise<void | boolean>;

/** A host event listed in a service plugin's `[service].events`. */
export type ServiceEvent = Readonly<{
  name:
    | "launch.start" | "launch.ready" | "launch.closed" | "launch.error"
    | "launch.surfacesChanged" | "launch.audioChanged" | "launch.discchange" | "launch.message"
    | "launch.achievementsessionchange" | "launch.achievement"
    | "launch.quickresumeerror" | "launch.suspend" | "launch.controllerchangeerror" | "launch.pauseresumeerror";
  /** The launch the event belongs to. */
  launch: number;
  launchable: string | null;
  /** When the host published the event, in milliseconds since the Unix epoch. */
  at: number;
  /** The payload the frontend receives for the same launch event. */
  detail: unknown;
}>;
/** Receives a service plugin's events in order, in a worker that lives between events. */
export type OnEvent = (event: ServiceEvent) => void | Promise<void>;
export type JobProgress = { readonly message?: string; readonly completed?: number; readonly total?: number };

export type PluginCacheFile = Digestible & Readonly<{
    readonly size: number,
    readable?: ReadableStream<Uint8Array>,
    writable?: WritableStream<Uint8Array | string>,
    read(offset: number, length: number): Promise<Uint8Array>,
    bytes(): Promise<Uint8Array>,
    text(): Promise<string>,
}>;
export type PluginCacheOpenOptions = { read?: boolean, write?: boolean, create?: boolean, truncate?: boolean };
/** A directory inside a plugin cache. Files opened in it are created on first write. */
export type PluginCacheDirectory = Readonly<{
    name: string,
    kind: "directory",
    open(path: string, options?: PluginCacheOpenOptions): PluginCacheFile,
    directory(path: string): PluginCacheDirectory,
    /** Deletes the directory and everything in it. Links inside it are removed, not followed. */
    delete(): Promise<void>,
}>;
export type PluginCache =DirectoryEntry & Readonly<{
    open(path: string, options?: PluginCacheOpenOptions): PluginCacheFile,
    directory(path: string): PluginCacheDirectory,
}>;

export type PluginStatement = Readonly<{
    run(values?: readonly unknown[]): Promise<{ changes: number, lastInsertRowid: number }>,
    get<T = Record<string, unknown>>(values?: readonly unknown[]): Promise<T | undefined>,
    all<T = Record<string, unknown>>(values?: readonly unknown[]): Promise<T[]>,
    iterate<T = Record<string, unknown>>(values?: readonly unknown[]): AsyncIterable<T>,
}>;
export type PluginDatabase = Readonly<{
    prepare(sql: string): PluginStatement,
    exec(sql: string): Promise<void>,
    batch(items: readonly (readonly [string, (readonly unknown[])?] | { sql: string, args?: readonly unknown[] })[], mode?: "read" | "write"): Promise<unknown[]>,
    transactionAsync<T>(callback: (database: PluginDatabase) => Promise<T>, mode?: "read" | "write"): Promise<T>,
    close(): Promise<void>,
}>;

export type ScrapeScalar = string | number | boolean;
export type ScrapeCandidate = Readonly<{ source: string, value: ScrapeScalar }>;
export type ScrapeInput = Readonly<{
    [key: `${string}.${string}`]: readonly ScrapeCandidate[];
    /** Raw dump files remain associated with their package, including CUE backing files. */
    packages: readonly (Package & Readonly<{ files: readonly (Pick<FileEntry, "name" | "kind" | "digest"> & { readonly size: number })[] }>)[];
}>;
/** Raw media bytes; use application/x-cue for media.cue. */
export type ScrapeInlineMedia = Readonly<{
    kind: "inline", mediaType: string, bytes: readonly number[],
}>;
export type ScrapeResult = Readonly<{ key: string, value: ScrapeScalar | ScrapeInlineMedia, source: string }>;
export type OnScrape = (input: ScrapeInput) => AsyncGenerator<ScrapeResult, void, void>;

export type Mountable = ReadonlyDirectory | DirEntry | Uint8Array | Configuration | Storage | Package | import("./channel.d.ts").Channel;

export type Filesystem = {
    /** Mounts a temporary scratch directory; mode defaults to rwx. */
    mount(target: string, options?: { mode?: string, format?: never }): string,
    /** Returns the emulator-visible mounted path, or the entrypoint inside a package. Missing parents outside explicit mounts become rwx scratch directories when the plan is finalized. Configurations refresh on flush and controller changes. */
    mount(target: string, source: Mountable, options: { mode: string, format?: never, flush?: boolean }): string,
    /**
     * A DirectoryCodec maps guest directories to storage paths.
     * A FolderCodec builds and splits the emulator's files. Both must be a codec module's default export.
     */
    mount(target: string, source: Storage, options: { mode: string, format?: import("./savegame.d.ts").FolderCodec<any> | import("./savegame.d.ts").DirectoryCodec, context?: Readonly<Record<string, string>>, flush?: boolean }): string,
    /** Publishes staged mounted-file and configuration changes to the running emulator. */
    flush(): void,
    path(path: string): string,
};

export type RenderOptions = Readonly<{
    ini?: Readonly<{
        /** Which values are wrapped in double quotes. Defaults to "none". */
        quote?: "none" | "strings" | "all",
        /** Backslash-escapes `\` and `"` inside quoted values. */
        escape?: boolean,
        /** Writes `key = value` instead of `key=value`. */
        spaces?: boolean,
    }>,
    /** Writes every output in this format instead of its own, such as "preferences" for an Android SharedPreferences file. */
    format?: "bml" | "datastore" | "harmony" | "ini" | "preferences" | "sqlite" | "toml" | "xml" | "yaml",
}>;

export type Configuration<Options = unknown> = {
    options(): Options,
    render(options?: RenderOptions): Readonly<Record<string, Uint8Array>>,
};

export type RepeatedSection<Options> = Readonly<{
    append(): Options,
}>;

/** digest() hashes the whole file; binary.digest() hashes and binary.bytes() reads the normalized executable. */
export type Package = import("@polymer-fe/types").Package & Digestible & Readonly<{ binary: Digestible & Readonly<{ bytes(): Promise<Uint8Array> }> }>;

export type ConfigurationChoice = import("@polymer-fe/types").ConfigurationChoice;
export type UserConfiguration = import("@polymer-fe/types").UserConfiguration;
type SharedConfigurationGroup<T> = import("@polymer-fe/types").ConfigurationGroup<T>;
type SharedConfigurationLayout<T> = import("@polymer-fe/types").ConfigurationLayout<T>;
type ExpandedConfigurationLayoutOption = import("@polymer-fe/types").ConfigurationLayoutOption;

export type ConfigurationLayoutOption =
    | Readonly<{ key: string, source: string }>
    | ExpandedConfigurationLayoutOption;
export type ConfigurationGroup = SharedConfigurationGroup<ConfigurationLayoutOption>;
export type ConfigurationLayout = SharedConfigurationLayout<ConfigurationLayoutOption>;
export type ConfigurationResult = ConfigurationLayout & Readonly<{
    values: UserConfiguration,
}>;

export type OnConfigure = (
    game: Package,
    userConfiguration?: UserConfiguration,
) => ConfigurationResult | Promise<ConfigurationResult>;

export type InputSourceSelector = import("@polymer-fe/types").InputSourceSelector;
export type ControllerDevice = import("@polymer-fe/types").ControllerDevice;
export type ControllerMapping = import("@polymer-fe/types").ControllerMapping;
export type ControllerTopology = import("@polymer-fe/types").ControllerTopology;
export type Resolution = import("@polymer-fe/types").Resolution;
export type EmulatorSurface = import("@polymer-fe/types").EmulatorSurface;
export type GraphicsHook = import("@polymer-fe/types").GraphicsHook;
export type InputHook = import("@polymer-fe/types").InputHook;

export type ParsedHotkey =
    | Readonly<{ kind: "keyboard", code: string, modifiers?: readonly string[] }>
    | Readonly<{ kind: "binding", player: number, keys: readonly string[] }>;

export type HotkeyAction = Readonly<{
    activate(): void,
}>;

export type Actions = Readonly<Record<string, HotkeyAction>>;

export interface ActionsContext {
    readonly actions: Actions;
}

export type PauseResumeContext = ActionsContext & Readonly<{
    pauseState: "pause" | "resume",
}>;

export type EmulatorLaunchable = Readonly<{
    package: Package,
}>;

/** Ordered discs. Mounting the set mounts its only package, or an M3U playlist of every disc. */
export type LaunchSet = readonly EmulatorLaunchable[];

/** Ordered discs supplied to onLaunch; mount their files before starting the emulator. */
export type EmulatorLaunchSet = Readonly<{
    launchSet: LaunchSet,
    initialDiscIndex: number,
}>;

export type DiscChangeContext = ActionsContext & Readonly<{
    launchSet: LaunchSet,
    index: number,
    filesystem: Filesystem,
}>;

export type OnDiscChange = (context: DiscChangeContext) => void | Promise<void>;

export type SaveCheckpointChange = Readonly<{
    path: string,
    kind: "file" | "directory" | "removed",
}>;

export type SaveCheckpointContext = Readonly<{
    storage: string,
    save: Readonly<{ id: string, path: string }>,
    changed: readonly SaveCheckpointChange[],
}>;

export type OnSaveCheckpoint = (context: SaveCheckpointContext) => boolean | Promise<boolean>;

export type StateContext = ActionsContext & Readonly<{
    slot: number,
    filesystem: Filesystem,
    directory: DirectoryResource,
}>;

export type QuitContext = ActionsContext & Readonly<{
    filesystem: Filesystem,
    directory: DirectoryResource,
    console: string,
    package: Package,
    userConfiguration?: UserConfiguration,
}>;

export type ControllerChangeContext<Options = unknown> = ActionsContext & Readonly<{
    topology: ControllerTopology,
    previousTopology: ControllerTopology,
    configuration: Configuration<Options>,
    filesystem: Filesystem,
}>;

export type SaveStates = Readonly<{
    directory: DirectoryResource,
    quickResume: Readonly<{ state: FileEntry, screenshot: FileEntry | null }> | null,
}>;

/** An update or DLC installed for the launched title, at `path` within the storage device `device`. */
export type InstalledAddon = Readonly<{
    /** The installed artifact's ID. On Nintendo platforms this is the add-on's 16-digit title ID. */
    id: string,
    depotType: "appupdate" | "appcontent",
    version: string | null,
    installed: Readonly<{ device: string, path: string }>,
}>;

export type FileAddon = Readonly<{
    id: string,
    depotType: "appupdate" | "appcontent",
    version: string,
    digest: string,
    member: string | null,
    bundled: boolean,
    components: number,
    extension: string,
    file: FileEntry,
}>;

export type Addon = InstalledAddon | FileAddon;

export type CodeListArgs = Readonly<{
    game: { serial: string | null; titleId: string | null; platform: string };
    format: string;
    file: FileEntry;
}>;
export type CodeEntry = Readonly<{
    id: string; name: string; body: string; section?: string; target?: string;
    source: "user" | "database" | "bundled"; category: "cheat" | "enhancement";
    hardcore: "blocked" | "allowed";
}>;
export type EnabledCode = CodeEntry & Readonly<{ format: string; sourceId: string; value: unknown }>;

export type EmulatorLaunchArgs<Options = unknown, Storages = Readonly<Record<string, Storage | undefined>>> =
    EmulatorLaunchSet & FirmwareContext & KeyReaderContext & Readonly<{
        console: string,
        addons: readonly Addon[],
        mods: readonly Readonly<{ entrypoint: string | null; capacity?: number; format: string; title: string; root: ReadonlyDirectory | FileEntry; required: boolean; revision: string; options: Record<string, unknown> | null; overrides: number }>[],
        codes: readonly EnabledCode[],
        controllerTopology: ControllerTopology,
        configuration: Configuration<Options>,
        filesystem: Filesystem,
        storage: Storages,
        /** Asks the theme for text or a choice while the game runs. */
        prompt(request: Omit<PromptRequest, "error"> & { error?: string | null }): Promise<PromptReply>,
        userConfiguration?: UserConfiguration,
        saveStates: SaveStates,
        /** The credentials the game's configuration turned on. */
        credentials: readonly string[],
        /** The relay address to give the emulator as its RetroAchievements server, or null when the game's configuration did not turn RetroAchievements on or it is not active for the launch. */
        retroAchievements: Readonly<{ host: string; hardcore: boolean }> | null,
    }>;

export type DepotType = import("@polymer-fe/types").DepotType;
export interface PlatformArtifact { id: string; label: string; version: string | null; depotType: DepotType; byteLength: number }
export interface PlatformDevice {
    readonly artifacts: readonly PlatformArtifact[];
    readonly id: string;
    readonly platform: string;
    /** Installs run in order. Unavailable while checking for updates. */
    install(source: string | PluginCacheFile): Promise<PlatformArtifact>;
}
export interface BootstrapContext extends FirmwareContext, KeyWriterContext { readonly settings: Record<string, unknown> }

export interface TitleUpdateQuery {
    readonly kind: "title";
    readonly titleId: string;
    /** Version of the base package in the library, if known. */
    readonly version: string | null;
    /** Installed NAND artifact backing the launchable, when the launchable is an artifact. */
    readonly artifactId: string | null;
}
export type TitleUpdate = import("@polymer-fe/types").UpdateCandidate & { kind: "title"; id: string };

export interface DownloadOptions {
    readonly transient?: boolean;
    /** Expected size of the complete file. */
    readonly byteLength?: number;
    /** Expected digest of the complete file. */
    readonly sha1?: string;
    readonly sha256?: string;
    /** The digest covers only the file's first `digestLength` bytes. */
    readonly digestLength?: number;
    /** The download fails once the file grows past this many bytes. */
    readonly maxByteLength?: number;
}
export interface UpdateContext extends FirmwareContext, KeyWriterContext {}
/** User-supplied BIOS files recognized by consolespec, separate from system software and keys. */
export type FirmwareLookup = { readonly name: string } | {
    readonly md5?: string;
    readonly sha1?: string;
    readonly sha256?: string;
};
export type FirmwareDescription = import("@polymer-fe/types").FirmwareDescription;
/** Mixed into onLaunch arguments and the onBootstrap context by the host. */
export interface FirmwareContext { readonly firmwareStore: FirmwareStore }
export interface FirmwareStore {
    list(): Promise<readonly FirmwareDescription[]>;
    /** Strings delegate to { name }. Hash objects use their first hash in property order. */
    open(name: string): Promise<FileEntry>;
    open(lookup: FirmwareLookup): Promise<FileEntry>;
}

export interface KeyIdentity { readonly namespace: "system" | "content"; readonly id: string }
export interface KeyInput extends KeyIdentity { readonly titleId?: string; readonly bytes: Uint8Array }
export interface KeyDescription extends KeyIdentity { readonly titleId?: string; readonly byteLength: number }
export interface KeyQuery { readonly namespace?: "system" | "content"; readonly titleId?: string }
export interface KeyReader {
    list(query?: KeyQuery): Promise<readonly KeyDescription[]>;
    open(identity: KeyIdentity): Promise<FileEntry>;
}
export interface KeyWriter extends KeyReader {
    put(records: readonly KeyInput[]): Promise<void>;
    remove(identity: KeyIdentity): Promise<boolean>;
}
export interface KeyReaderContext { readonly keyStore: KeyReader }
export interface KeyWriterContext { readonly keyStore: KeyWriter }

/** What `onAuthenticate` returns and the host stores in the platform keyring. */
export type Credentials = Readonly<{ username: string; secrets: Readonly<Record<string, string>> }>;

/** What the optional `onUserInfo` export returns for an active credential: the name and avatar themes show. */
export type UserInfo = Readonly<{ username: string; avatarUrl: string | null }>;

/** The login window's browser session, for requests made as the logged-in user. */
export interface LoginSession {
  /** Runs `fetch` inside the login page; limited to the credential's `origins`. */
  fetch(url: string, init?: Readonly<{
    method?: "GET" | "POST";
    headers?: Readonly<Record<string, string>>;
    body?: string;
  }>): Promise<Readonly<{ status: number; url: string; text: string }>>;
}
