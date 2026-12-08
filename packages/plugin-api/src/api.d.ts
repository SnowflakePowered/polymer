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

export type PluginStorage = Readonly<{
    getItem<T = unknown>(key: string): T | null,
    setItem(key: string, value: unknown): void,
}>;

export type OnUpdateContents = () => void | Promise<void>;
export type OnPluginLoad = () => void | boolean | Promise<void | boolean>;

/** A host event listed in a service plugin's `[service].events`. */
export type ServiceEvent = Readonly<{
  name:
    | "launch.start" | "launch.ready" | "launch.closed" | "launch.error"
    | "launch.surfacesChanged" | "launch.audioChanged" | "launch.discchange" | "launch.message"
    | "launch.achievementsessionchange" | "launch.achievement"
    | "launch.quickresumeerror" | "launch.controllerchangeerror" | "launch.pauseresumeerror";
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

export type Mountable = DirEntry | Uint8Array | Configuration | Storage | Package | import("polymer:channel").Channel;

export type Filesystem = {
    /** Mounts a temporary scratch directory; mode defaults to rwx. */
    mount(target: string, options?: { mode?: string, format?: never }): string,
    /** Returns the emulator-visible mounted path, or the entrypoint inside a package. Missing parents outside explicit mounts become rwx scratch directories when the plan is finalized. Configurations refresh on flush and controller changes. */
    mount(target: string, source: Mountable, options: { mode: string, format?: never }): string,
    /** Memory-card storage defaults to the raw format when format is omitted. */
    mount(target: string, source: Storage, options: { mode: string, format?: string }): string,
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
}>;

export type Configuration<Options = unknown> = {
    options(): Options,
    render(options?: RenderOptions): Readonly<Record<string, Uint8Array>>,
};

export type RepeatedSection<Options> = Readonly<{
    append(): Options,
}>;

/** digest() hashes the whole file; binary.digest() hashes the normalized executable. */
export type Package = import("@polymer-fe/types").Package & Digestible & Readonly<{ binary: Digestible }>;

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

export type InputSourceSelector =
    | Readonly<{ kind: "keyboardMouse" }>
    | Readonly<{ kind: "device", deviceId: string }>;

export type ControllerDevice = Readonly<{
    id: string,
    name: string,
    profile: string | null,
    vendorId: number | null,
    productId: number | null,
    serial: string | null,
    role: "Whole" | "LeftHalf" | "RightHalf",
    capabilities: readonly string[],
}>;

export type ControllerMapping = Readonly<{
    target: Readonly<{ group: string, port: number }>,
    gamepad: number,
    source: InputSourceSelector | null,
    layout: string,
    connected: boolean,
    device?: ControllerDevice,
    mouse: boolean,
    projectionMode: "name" | "position" | "custom",
    orientation: "vertical" | "horizontal",
    mapping: Readonly<Record<string, string>>,
    pointer: Readonly<{
        source: "none" | "deviceNative" | "hostMouse" | "deviceThenHostMouse",
        mode: "none" | "relative" | "absoluteDevice" | "absoluteScreen",
    }>,
}>; 

export type ControllerTopology = Readonly<{
    mappings: readonly ControllerMapping[],
}>;

export type GraphicsHook = "vulkan" | "d3d11" | "d3d12" | "opengl" | "metal";
export type InputHook = "sdl2" | "sdl3" | "bluetooth-api-win32" | "xinput";

export type UiNodeSnapshot = Readonly<{
    role: string,
    name: string | null,
    value: string | null,
    stableId: string | null,
    states: Readonly<Record<string, unknown>>,
}>;

export type UiLocator = {
    nth(index: number): UiLocator,
    all(options?: { limit?: number }): Promise<readonly UiNodeSnapshot[]>,
    snapshot(): Promise<UiNodeSnapshot>,
    click(options?: { button?: string, count?: number }): Promise<void>,
    press(): Promise<void>,
    select(): Promise<void>,
    toggle(): Promise<void>,
    selectOption(name: string): Promise<void>,
};

export type UiWindow = {
    readonly id: number,
    readonly keyboard: {
        press(
            code: string,
            options?: { modifiers?: readonly string[], repeat?: boolean },
        ): Promise<void>,
    },
    locator(selector: string): UiLocator,
    setLogicalFocus(): Promise<void>,
};

export type UiAutomation = {
    windows(query?: {
        /** Rust-regex pattern matched against the window title. */
        pattern?: string,
        /** Accessibility selector that must match within the window. */
        selector?: string,
    }): Promise<readonly UiWindow[]>,
    waitForWindow(
        query: {
            /** Rust-regex pattern matched against the window title. */
            pattern?: string,
            /** Accessibility selector that must match within the window. */
            selector?: string,
        },
        options?: { timeoutMs?: number },
    ): Promise<UiWindow>,
};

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

export type EmulatorLaunchArgs<Options = unknown, Storages = Readonly<Record<string, Storage | undefined>>> =
    EmulatorLaunchSet & FirmwareContext & KeyReaderContext & Readonly<{
        console: string,
        /** Updates and DLC installed beside the launched title. */
        addons: readonly InstalledAddon[],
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
        retroAchievements: Readonly<{ host: string }> | null,
    }>;

export type DepotType = "system" | "app" | "appcontent" | "appupdate";
export interface PlatformArtifact { id: string; label: string; version: string | null; depotType: DepotType; byteLength: number }
export interface PlatformDevice {
    readonly artifacts: readonly PlatformArtifact[];
    readonly id: string;
    readonly platform: string;
    /** Installs run in order. Unavailable while checking for updates. */
    install(source: string | PluginCacheFile): Promise<PlatformArtifact>;
}
export interface BootstrapContext extends FirmwareContext, KeyWriterContext { readonly settings: Record<string, unknown> }

export interface UpdateQuery {
    readonly titleId: string;
    /** Version of the base package in the library, if known. */
    readonly version: string | null;
    /** Installed NAND artifact backing the launchable, when the launchable is an artifact. */
    readonly artifactId: string | null;
}
export interface UpdateCandidate {
    readonly titleId: string;
    readonly version: string;
    readonly label: string;
    readonly byteLength: number | null;
    /** Plugin-defined JSON-safe payload returned unchanged to onFetchUpdate. */
    readonly source: unknown;
}

export interface DownloadOptions {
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
export type CheckUpdates = (title: UpdateQuery, device: PlatformDevice, context: UpdateContext) => AsyncGenerator<UpdateCandidate, void, void>;
/**
 * Downloads one candidate into a plugin cache and returns the depot the host installs: a
 * single file, or a cache directory holding every file of the depot.
 */
export type FetchUpdate = (candidate: UpdateCandidate, context: UpdateContext) => Promise<PluginCacheFile | PluginCacheDirectory>;

/** User-supplied BIOS files recognized by consolespec, separate from system software and keys. */
export type FirmwareLookup = { readonly name: string } | {
    readonly md5?: string;
    readonly sha1?: string;
    readonly sha256?: string;
};
export interface FirmwareDescription {
    readonly platform: string;
    readonly label: string;
    readonly names: readonly string[];
    readonly byteLength: number;
}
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

/** The login window's browser session, for requests made as the logged-in user. */
export interface LoginSession {
  /** Runs `fetch` inside the login page; limited to the credential's `origins`. */
  fetch(url: string, init?: Readonly<{
    method?: "GET" | "POST";
    headers?: Readonly<Record<string, string>>;
    body?: string;
  }>): Promise<Readonly<{ status: number; url: string; text: string }>>;
}
