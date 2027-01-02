import type { Digestible, FirmwareDescription, UpdateCandidate } from "@polymer-fe/types";
import type { Job } from "./jobs";

export type LibraryMetadataInput = Readonly<{
  key: string;
  source?: string;
  data:
    | Readonly<{ kind: "scalar"; value: string | number | boolean }>
    | Readonly<{ kind: "inline"; mediaType: string; bytes: Uint8Array }>
    | Readonly<{ kind: "object"; mediaType: string; path: string }>;
}>;

/** A launchable as plain data, the way it appears inside job details. */
export type LibraryLaunchableData = Readonly<{
  preparation?: Readonly<{ state: "pending" | "ready" | "failed"; error: string | null }> | null;
  id: string;
  binaryId: string;
  uri: string;
  serial: string | null;
  titleId: string | null;
  parentBinaryId: string | null;
  platform: string;
  /** Recorded by the relay when the game runs with RetroAchievements, else resolved by the retroachievements-scraper plugin; null when neither knows the game. */
  retroAchievements?: Readonly<{ gameId: number; hash: string }> | null;
}>;

export type LibraryLaunchable = Digestible & LibraryLaunchableData & Readonly<{ binary: Digestible }>;

export type LibraryMetadata = Readonly<{
  id: string;
  parentBinaryId: string;
  key: string;
  source: string;
  producer: string;
  ordinal: number;
  data:
    | Readonly<{ kind: "scalar"; value: string | number | boolean }>
    | Readonly<{
      kind: "media"; mediaType: string; storage: "inline" | "object"; sourceUrl: string | null;
      width: number | null; height: number | null;
      blurhash: string | null;
    }>;
}>;

export type LibraryGame = Readonly<{
  id: string;
  platform: string;
  title: string;
  /** Each launchable carries the update candidates its last check found, oldest first. */
  launchables: readonly (LibraryLaunchable & Readonly<{ updates: readonly UpdateCandidate[] }>)[];
  metadata: readonly LibraryMetadata[];
}>;

export type LibraryGameQuery = Readonly<{
  text?: string;
  platforms?: readonly string[];
  sort?: "title" | "platform" | "added";
  descending?: boolean;
  offset?: number;
  limit?: number;
  /** Only these metadata keys are returned for each game. */
  metadataKeys?: readonly string[];
  /** Only games with a metadata value equal to each of these scalars. */
  where?: Readonly<Record<string, string | number | boolean>>;
}>;

/**
 * Keys every frontend shares. `user.*` values are set with `library.metadata.set`; a
 * `user.category.<slug>` value is the category's display name. `play.*` values are recorded by
 * the host when a launch becomes ready and when it closes.
 */
export type LibraryUserKey = "user.favorite" | "user.hidden" | "user.rating" | `user.category.${string}`;
export type LibraryPlayKey =
  /** Launches that reached `ready`. */
  | "play.count"
  /** When the last launch became ready, in milliseconds since the Unix epoch. */
  | "play.last"
  /** Seconds between `ready` and `closed`, summed over launches. */
  | "play.time"
  /** Name of the emulator a launch was suspended in; cleared when that emulator launches the game again. */
  | "play.suspended"
  /** Save-state revision of the emulator the game was suspended in. */
  | "play.suspended.version";

export type GameImport = Readonly<{ launchable: LibraryLaunchable; job: Job | null }>;
/** What an import found and applied, as `detail.result` of its completed `import` job. */
export type ModSetting = Readonly<{ xml: string; "section-name": string; "option-name": string; "option-id": string; choice: number; choices: string[] }>;
export type LibraryMod = Readonly<{ entrypoint: string | null; settings: ModSetting[]; requiresVariant: boolean; id: string; name: string; format: string; digest: string; lineage: string; title: string | null; platform: string | null; platforms: string[] | null; stack: string | null; sourceSize: number | null; sourceCrc32: number | null }>;
export type VariantDisc = Readonly<{ base: string; steps: readonly string[]; options?: Record<string, unknown> }>;
export type VariantInfo = Readonly<{ binaryId: string; root: string; base: string | null; baseBinary: string; steps: readonly string[]; options: Record<string, unknown>; filename: string; byteLength: number; saveKey: string; chain: string }>;
export type ModBinding = Readonly<{ modId: string; enabled: boolean; options?: unknown }>;
export type ModCode = Readonly<{ format: string; sourceId: string; id: string; name: string; enabled: boolean; value?: unknown }>;
export type LibraryImportResult =
  | Readonly<{ kind: "mods"; mods: readonly Pick<LibraryMod, "id" | "name" | "format">[] }>
  | Readonly<{ kind: "patch"; id: string; name: string; format: string }>
  | Readonly<{ kind: "games"; imports: readonly Readonly<{ launchable: LibraryLaunchableData; job: Job | null }>[] }>
  | Readonly<{ kind: "firmware"; firmware: FirmwareDescription }>
  | Readonly<{ kind: "installables"; installables: readonly InstallablePackage[] }>
  | Readonly<{ kind: "system"; platform: string; path: string; filename: string; version: string }>
  | Readonly<{ kind: "addons"; platform: string; count: number }>
  | Readonly<{ kind: "keys"; platform: string; count: number }>;

export type InstallablePackage = Readonly<{ path: string; filename: string; platform: string; titleId: string | null }>;

export type ImportedKey = Readonly<{ namespace: "system" | "content"; id: string; titleId?: string; byteLength: number }>;

/** A watched folder whose games and in-place titles are imported automatically. */
export type LibrarySource = Readonly<{
  id: string;
  root: string;
  createdAt: number;
  /** `offline` while the root is unreachable; nothing it imported is removed meanwhile. */
  state: "watching" | "scanning" | "offline" | "idle";
}>;

export interface LibrarySourcesApi extends EventTarget {
  list(): Promise<LibrarySource[]>;
  /** Adds a folder, by path or picked handle, then watches and scans it. Adding a folder twice returns the existing source. */
  add(folder: string | FileSystemDirectoryHandle): Promise<LibrarySource>;
  /** Removes a source and every game it imported that no other source covers. Explicit imports are kept. */
  remove(id: string): Promise<void>;
  /** Starts a `scan` job for the source, unless one is running. */
  scan(id: string): Promise<void>;
}
// Events: `change` (detail LibrarySource[])
// LibraryApi events: `metadatachange` (detail { rootBinaryId, keys })

export interface LibraryApi extends EventTarget {
  readonly sources: LibrarySourcesApi;
  /**
   * Starts an `import` job for a path, or returns the active one for the same path. Installable
   * packages install into `storage`, or into the first NAND for their platform, created if needed.
   */
  import(input: { path: string | FileSystemHandle; storage?: string }): Promise<Job>;
  /**
   * Runs a `migration` plugin over another frontend's folder: its folders become sources, its
   * other files are imported, and the metadata it kept is applied to each file once identified.
   */
  migrate(pluginId: string, folder: FileSystemDirectoryHandle): Promise<Readonly<{ sources: LibrarySource[]; jobs: Job[] }>>;
  readonly updates: Readonly<{
    /**
     * Starts an in-memory `check` job for a library title, installed or not; when it
     * completes, its detail holds `candidates`.
     */
    check(launchableId: string): Promise<Job>;
    /**
     * Starts an `update` job that downloads one candidate as a depot. When it completes, its
     * detail holds the `depot` path, a file or directory, and the id of the child `install`
     * job it queued.
     */
    fetch(launchableId: string, candidate: UpdateCandidate): Promise<Job>;
  }>;
  importKey(platform: string, namespace: "system" | "content", key: Uint8Array | string, titleid?: string): Promise<ImportedKey>;
  /** BIOS and other firmware files installed through `import`. */
  readonly firmware: Readonly<{
    list(platform: string): Promise<FirmwareDescription[]>;
    platforms(): Promise<string[]>;
  }>;
  readonly keys: Readonly<{
    list(platform: string, options?: { namespace?: "system" | "content" }): Promise<ImportedKey[]>;
    platforms(): Promise<string[]>;
    /** False only when the title needs a license and no key for it has been imported. */
    licensed(platform: string, titleId: string): Promise<boolean>;
    remove(platform: string, namespace: "system" | "content", id: string): Promise<boolean>;
  }>;
  readonly mods: Readonly<{
    formats(): Promise<readonly Readonly<{ id: string; provider: string; class: "console" | "emulator"; label: string; platforms: string[]; version: number }>[]>;
    list(): Promise<LibraryMod[]>;
    summary(game: string): Promise<{format: string; title: string; overrides: number; files: number}[]>;
    compatible(base: string): Promise<string[]>;
    remove(id: string): Promise<void>;
    variant(id: string): Promise<VariantInfo | null>;
    create(name: string, discs: readonly VariantDisc[], revisions?: Record<string, string>): Promise<string>;
    update(id: string, name: string, discs: readonly VariantDisc[], revisions?: Record<string, string>): Promise<string>;
    stack: Readonly<{
      get(game: string): Promise<ModBinding[]>;
      set(game: string, bindings: readonly ModBinding[]): Promise<ModBinding[]>;
    }>;
    codes: Readonly<{
      list(game: string): Promise<ModCode[]>;
      toggle(game: string, format: string, source: string, id: string, enabled: boolean, value?: unknown): Promise<void>;
    }>;
  }>;
  readonly games: Readonly<{
    /**
     * Pages through root games. Without `text`, games come in `sort` order; with `text`, by
     * fuzzy title match quality. `total` counts every game matching the filters.
     */
    list(options?: LibraryGameQuery): Promise<Readonly<{ games: LibraryGame[]; total: number }>>;
    platforms(): Promise<string[]>;
    get(rootBinaryId: string): Promise<LibraryGame | null>;
    delete(rootBinaryId: string): Promise<void>;
  }>;
  readonly launchables: Readonly<{
    add(input: { path: string; platform?: string; parentBinaryId?: string; artifact?: { storage: string; id: string; entrypoint?: string; package?: string } }): Promise<Readonly<{ launchable: LibraryLaunchable; job: Job | null; imports?: readonly GameImport[] }>>;
    find(uri: string): Promise<LibraryLaunchable | null>;
    delete(id: string): Promise<void>;
  }>;
  readonly metadata: Readonly<{
    add(rootBinaryId: string, input: LibraryMetadataInput & { source: string }): Promise<LibraryMetadata>;
    update(id: string, input: LibraryMetadataInput & { source: string }): Promise<LibraryMetadata>;
    delete(id: string): Promise<void>;
    replace(rootBinaryId: string, source: string, inputs: readonly LibraryMetadataInput[]): Promise<LibraryMetadata[]>;
    /** Sets or, with `null`, clears one scalar the user owns on a game, visible to every frontend. `play.*` keys are rejected. */
    set(rootBinaryId: string, key: LibraryUserKey | (string & {}), value: string | number | boolean | null): Promise<void>;
    text(id: string): Promise<string>;
    url(id: string): Promise<string>;
  }>;
}
