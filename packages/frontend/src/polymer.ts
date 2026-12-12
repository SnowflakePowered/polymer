export interface HTMLTrackedSurfaceElement extends HTMLElement {
  readonly preferredSize: Readonly<{ width: number; height: number }>;
  /** Moves a loaded preset onto this surface. A preset attaches once. */
  attachShader(preset: ShaderPreset): FilterChain;
  /**
   * Encodes the latest raw frame of the emulator surface, before shaders.
   * Rejects NotSupportedError for other types and InvalidStateError before the first frame.
   */
  captureSurface(type?: CaptureType): Promise<Uint8Array>;
}

export type CaptureType = "image/png" | "image/jpeg" | "image/webp";

export interface HTMLTrackedSurfaceGroupElement extends HTMLElement {
  /** Moves a loaded preset onto every surface stitched into this group. */
  attachShader(preset: ShaderPreset): FilterChain;
}

export interface ShaderPresetOptions {
  /**
   * `content` renders over the composed surfaces; `element` over the whole box, for bezels.
   * `auto`, the default, measures which one the preset needs when it loads.
   */
  viewport?: "auto" | "content" | "element";
  /** The source's display aspect ratio. Inferred from the composed surfaces when omitted. */
  aspectRatio?: number;
}

export interface ShaderParameter {
  readonly id: string;
  readonly description: string;
  readonly initial: number;
  readonly minimum: number;
  readonly maximum: number;
  readonly step: number;
  readonly value: number;
}

/** A librashader preset loaded from a `file:` or `theme:` URL. */
export interface ShaderPreset {
  readonly ready: Promise<ShaderPreset>;
  readonly parameters: readonly ShaderParameter[];
  /** The viewport the preset renders into, once loaded. */
  readonly viewport: "content" | "element" | undefined;
}

export interface ShaderPresetConstructor {
  new (url: string | URL, options?: ShaderPresetOptions): ShaderPreset;
}

/** A preset found in the shader folder. */
export interface ShaderPresetEntry {
  readonly name: string;
  /** Folder of the preset inside the shader folder, with `/` separators. */
  readonly category: string;
  /** Path of the preset inside the shader folder, with `/` separators. */
  readonly relativePath: string;
  readonly url: string;
}

/** The `shaders_slang` folder in Polymer storage, read on every call. */
export interface ShadersApi {
  list(): Promise<ShaderPresetEntry[]>;
  /** Presets whose name and folder contain every whitespace-separated term. */
  search(query: string, options?: { limit?: number }): Promise<ShaderPresetEntry[]>;
  resolve(relativePath: string): Promise<ShaderPresetEntry | null>;
}

/** A preset attached to an element, rendering in the compositor. */
export interface FilterChain {
  /** Whether this preset is still the one attached to its element. */
  readonly attached: boolean;
  readonly parameters: readonly ShaderParameter[];
  getParameter(id: string): number | undefined;
  setParameter(id: string, value: number): void;
  /** The number of passes enabled, once set. */
  get passesEnabled(): number | undefined;
  set passesEnabled(count: number);
  detach(): void;
}

export type GraphicsHook = "vulkan" | "d3d11" | "d3d12" | "opengl" | "metal";

/** The machine's battery. `level` runs from 0 to 1 and is null when the system does not report it. */
export type BatteryStatus = Readonly<{ level: number | null; charging: boolean; pluggedIn: boolean }>;

/** The machine's network connection. `strength` is the 0 to 1 signal of a wireless link. */
export type NetworkStatus = Readonly<{
  connected: boolean;
  internet: boolean;
  kind: "wifi" | "ethernet" | "cellular" | "other" | null;
  strength: number | null;
}>;

/** The Polymer host's process and machine, mirroring the `polymer:sys` plugin module. */
export type SystemApi = Readonly<{
  osIdentifier: string;
  graphicsApis: readonly GraphicsHook[];
  pid: number;
  /** The battery, or null when the machine has none or its state is unknown. */
  battery(): Promise<BatteryStatus | null>;
  /** The network connection, or null when this platform cannot report it. */
  network(): Promise<NetworkStatus | null>;
}>;
export type InputHook = "sdl2" | "sdl3" | "bluetooth-api-win32" | "xinput";
export type ProjectionMode = "name" | "position" | "custom";
export type Orientation = "vertical" | "horizontal";
export type PointerMode = "none" | "relative" | "absoluteDevice" | "absoluteScreen";

export type InputSourceSelector =
  | { kind: "keyboardMouse" }
  | { kind: "device"; deviceId: string };

export type InputCalibration = Readonly<{
  sticks?: readonly (Readonly<{
    center: readonly [number, number];
    min: readonly [number, number];
    max: readonly [number, number];
    deadZone: number;
    outerDeadZone: number;
  }> | null)[];
  triggers?: readonly (Readonly<{ min: number; max: number; deadZone: number }> | null)[];
  motion?: Readonly<{
    accelerometerBias: readonly [number, number, number];
    accelerometerScale: readonly [number, number, number];
    gyroscopeBias: readonly [number, number, number];
    gyroscopeScale: readonly [number, number, number];
  }>;
  pointer?: Readonly<{
    sensorBar: "above" | "below";
    sensitivity: 1 | 2 | 3 | 4 | 5;
    mode: "basic" | "extended" | "full";
  }>;
}>;

export type InputState = Readonly<{
  buttons: number;
  leftStick: readonly [number, number];
  rightStick: readonly [number, number];
  leftTrigger: number;
  rightTrigger: number;
  accelerometer: readonly [number, number, number];
  gyroscope: readonly [number, number, number];
  orientation: readonly [number, number, number, number] | null;
  pointer: Readonly<{ position: readonly [number, number]; delta: readonly [number, number]; flags: number; kind: string }>;
  battery: Readonly<{ level: number; charging: boolean }>;
}>;

export interface InputCalibrationCapture {
  readonly progress: number;
  finish(): InputCalibration;
  cancel(): void;
}

export interface InputApi extends EventTarget {
  get(index: number): InputState | null;
}

export type ControllerDevice = {
  readonly id: string;
  readonly name: string;
  readonly profile: string | null;
  readonly vendorId: number | null;
  readonly productId: number | null;
  readonly serial: string | null;
  readonly role: "Whole" | "LeftHalf" | "RightHalf";
  readonly capabilities: readonly string[];
};

export type ManagedControllerDevice = ControllerDevice & Readonly<{
  index: number | null;
  connected: boolean;
  battery: Readonly<{ level: number | null; charging: boolean }> | null;
  pairing?: boolean;
}>;

export type ControllerPlayer = {
  readonly index: number;
  readonly controller: ManagedControllerDevice | null;
};

export type InputLayout = Readonly<{
  id: string;
  name: string;
  consoles: readonly string[];
  horizontal: boolean;
  elements: readonly Readonly<{ id: string; key: string; label: string; kind: string }>[];
}>;

export type MappingScope =
  | Readonly<{ kind: "source"; source: InputSourceSelector }>
  | Readonly<{ kind: "game"; launchable: string; group: string; port: number; source?: InputSourceSelector }>;

/** `null` mode or orientation inherits: from the device at source scope (defaulting to Name and vertical), from the source profile at game scope. */
export type InputMapping = Readonly<{
  mode?: ProjectionMode | null;
  orientation?: Orientation | null;
  /** Layout target to source expression, or `none`. A source is a standard pad key (`button.a`), `key.<KeyboardEvent.code>`, `mouse.button.<n>`, `mouse.delta.<x|y>` or `mouse.position.<x|y>`. */
  overrides: Readonly<Record<string, string>>;
}>;

/** At game scope, `bindings` is resolved against the default source profile; the device is unknown before launch. */
export type ResolvedInputMapping = InputMapping & Readonly<{
  bindings: Readonly<Record<string, string>>;
  inherited: "game" | "device" | "type" | "default";
}>;

export type BluetoothAvailability = "unknown" | "available" | "unavailable";

export interface ConnectionSession extends EventTarget {
  readonly id: string;
  readonly active: boolean;
  readonly discovery: Readonly<{ active: boolean }>;
  readonly candidates: readonly ManagedControllerDevice[];
  readonly players: readonly ControllerPlayer[];
  readonly joinRequests: readonly ManagedControllerDevice[];
  connect(id: string): Promise<void>;
  join(source: InputSourceSelector, target: Readonly<{ index: number; group?: string | null }>): Promise<void>;
  commit(): Promise<void>;
}

export interface ControllersApi extends EventTarget {
  readonly availability: Readonly<{
    osBle: BluetoothAvailability;
    winUsb: BluetoothAvailability;
  }>;
  readonly devices: readonly ManagedControllerDevice[];
  readonly connected: readonly ManagedControllerDevice[];
  readonly players: readonly ControllerPlayer[];
  readonly layouts: readonly InputLayout[];
  /** Standard pad sources. `buttons[i]` is the source for bit `i` of `InputState.buttons`. */
  readonly pad: Readonly<{ buttons: readonly string[]; axes: readonly string[] }>;
  readonly activeConnectionSession: ConnectionSession | null;
  startConnectionSession(): Promise<ConnectionSession>;
  rumble(index: number, options: Readonly<{ lowFrequency: number; highFrequency: number; durationMs: number }>): void;
  recenter(index: number): void;
  calibrate(deviceId: string, calibration: InputCalibration): InputCalibration;
  getCalibration(deviceId: string): InputCalibration;
  resetCalibration(deviceId: string): InputCalibration;
  beginCalibration(deviceId: string, kind: "stickCenter" | "stickRange" | "triggerRange" | "motionBias"): InputCalibrationCapture;
  configurePointer(deviceId: string, pointer: NonNullable<InputCalibration["pointer"]>): InputCalibration;
  disconnect(id: string): Promise<void>;
  forget(id: string): Promise<void>;
  getMapping(scope: MappingScope, layoutId: string): Promise<ResolvedInputMapping>;
  setMapping(scope: MappingScope, layoutId: string, mapping: InputMapping): Promise<ResolvedInputMapping>;
  resetMapping(scope: MappingScope, layoutId: string): Promise<ResolvedInputMapping>;
}

export type TrackedSurface = {
  index: number;
  rotation: number;
  selector?: string;
  attach: HTMLTrackedSurfaceElement;
};

export type ControllerMapping = {
  target: Readonly<{ group: string; port: number }>;
  gamepad: number;
  source?: InputSourceSelector;
  connected: boolean;
  device?: ControllerDevice;
  mouse: boolean;
  layout: string;
  projectionMode?: ProjectionMode;
  orientation?: Orientation;
  /** Overrides on top of `projectionMode`: logical input expression to physical input expression, or `none`. */
  mapping: Record<string, string>;
  pointer: Readonly<{
    source: "none" | "deviceNative" | "hostMouse" | "deviceThenHostMouse";
    mode: PointerMode;
  }>;
};

export type ControllerTopology = Readonly<{
  mappings: readonly ControllerMapping[];
}>;

export type EmulatorSurface = {
  index: number;
  pattern?: string;
  rotation?: number;
};
export type EmulatorRenderSelection = RenderSelection<EmulatorSurface>;

export type Resolution = readonly [number, number];
export type RenderSelection<S> = {
  hooks: { graphics: GraphicsHook[] };
  surfaces: S[];
};

export type LaunchOptions = LaunchFields & RenderSelection<TrackedSurface>;

type LaunchFields = {
  command: string;
  /** Native path, obtained with filesystem.path() for a virtual directory. */
  workingDirectory?: string;
  /** Environment overrides as [name, value] pairs. */
  env?: readonly (readonly [string, string])[];
  arguments: string[];
  isolated: boolean;
  hooks: Readonly<{
    graphics: GraphicsHook[];
    input: InputHook[];
    scripts?: string[];
  }>;
  controllerTopology: ControllerTopology;
  machine: string;
  launchable?: string;
  preparedFilesystem?: string;
  controllerSession?: string;
  launchSet?: readonly LibraryLaunchable[];
  initialDiscIndex?: number;
  canChangeDisc?: boolean;
  saveStates?: Readonly<{ max: number; revision?: string }> | null;
  quickResume?: Readonly<{ screenshot: Blob | null }> | null;
  quickResumeCache?: Readonly<{ key: string; revision: string }> | null;
  /** Handle from onLaunch when RetroAchievements is active for the launch. */
  achievements?: string | null;
};

export type LaunchRequest = LaunchFields & RenderSelection<Omit<TrackedSurface, "attach">>;

export type TextInputButton = Readonly<{
  label: string;
  role: "accept" | "reject" | "destructive" | "action" | "help" | "yes" | "no" | "reset" | "apply" | null;
}>;

/** Detail of the `textinput` launch event, raised when the emulator asks for text or a choice. */
export type TextInputRequest = Readonly<{
  id: number;
  kind: "keyboard" | "message";
  title: string;
  text: string;
  initialText?: string;
  maxLength?: number | null;
  error: string | null;
  buttons: readonly TextInputButton[];
}>;

export type TextInputAnswer = Readonly<{ button: number | null; text?: string | null }>;

export type LaunchState = "pending" | "starting" | "ready" | "closing" | "closed" | "error";

export interface LaunchInstance extends EventTarget {
  readonly id: number;
  readonly state: LaunchState;
  readonly error: Error | null;
  readonly request: Readonly<LaunchOptions>;
  readonly ready: Promise<void>;
  readonly closed: Promise<void>;
  readonly surfaces: readonly TrackedSurface[];
  readonly audio: Readonly<{ available: boolean; volume: number; muted: boolean }>;
  /** Null when the emulator plugin does not support save states. */
  readonly saveStates: SaveStateStore | null;
  readonly quickResume: Readonly<{ screenshot: Blob | null }> | null;
  /** Null until the emulator starts a RetroAchievements session, and for launches without RetroAchievements. */
  readonly achievements: AchievementSession | null;
  readonly canChangeDisc: boolean;
  /** Last successfully selected disc; initialized before the emulator starts. */
  readonly currentDiscIndex: number;
  /** Immutable snapshot, in the same order supplied to configuration.onLaunch. */
  getLaunchSet(): readonly LibraryLaunchable[];
  /** Resolves after onDiscChange completes; rejects if unavailable, not ready, or invalid. */
  changeDisc(index: number): Promise<void>;
  send(messageName: string, args?: unknown): void;
  /** Answers a `textinput` event. A null button cancels the dialog. */
  answerTextInput(id: number, answer: TextInputAnswer): void;
  setVolume(volume: number): void;
  setMuted(muted: boolean): void;
  activateInput(): void;
  deactivateInput(): void;
  setPauseState(pauseState: "pause" | "resume", timeoutMs?: number): Promise<void>;
  close(): void;
}

export type Achievement = Readonly<{
  id: number;
  title: string;
  description: string;
  points: number;
  badgeUrl: string;
  badgeLockedUrl: string;
  unofficial: boolean;
  unlocked: Readonly<{ at: string; hardcore: boolean }> | null;
}>;

export type AchievementSession = Readonly<{
  game: Readonly<{ id: number; title: string; icon: string; hash: string }>;
  hardcore: boolean;
  achievements: readonly Achievement[];
  /** Latest rich presence text the emulator reported. */
  presence: string | null;
  /** Account score after the latest unlock in this session. */
  score: Readonly<{ hardcore: number; softcore: number }> | null;
}>;

export type AchievementUnlock = Readonly<{
  achievement: Achievement;
  hardcore: boolean;
  /** True when rcheevos submitted a queued unlock after reconnecting. */
  delayed: boolean;
  remaining: number | null;
}>;

export interface EmulatorApi extends EventTarget {
  readonly activeLaunch: LaunchInstance | null;
  readonly LaunchInstance: { prototype: LaunchInstance };
  launch(options: LaunchOptions): LaunchInstance;
}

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
  /** Allowed values; empty when any value of the default's type is allowed. */
  choices: readonly unknown[];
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
  /** Opens the theme picker. Resolves with the chosen theme's plugin ID right before the shell reloads into it, or `null` when dismissed. */
  pickTheme(): Promise<string | null>;
}

/** `#rrggbb` or `#rrggbbaa`. */
export type ChromeColor = string;

export type ChromeText = Readonly<{
  /** A font file URL, resolved against the shell document. */
  font?: string;
  size?: number;
  color?: ChromeColor;
  uppercase?: boolean;
}>;

export type ChromeButton = Readonly<{
  fill?: ChromeColor;
  text?: ChromeColor;
  stroke?: ChromeColor;
  focusFill?: ChromeColor;
  focusText?: ChromeColor;
}>;

/** The look of host-drawn prompts and the loading card. Unset fields keep the host's Fluent defaults. */
export type ChromeStyle = Readonly<{
  scrim?: ChromeColor;
  surface?: ChromeColor;
  /** Defaults to `surface` when only that is given. */
  footer?: ChromeColor;
  border?: ChromeColor;
  borderWidth?: number;
  /** Defaults to `border`. */
  divider?: ChromeColor;
  shadow?: ChromeColor;
  rounding?: number;
  padding?: number;
  /** The widest the dialog grows, in CSS pixels; it narrows to fit the window. */
  width?: number;
  /** `uppercase` here also applies to choice names and button labels. */
  title?: ChromeText;
  body?: ChromeText;
  /** Aligns the title and message. */
  align?: "start" | "center";
  titleUnderline?: boolean;
  accent?: ChromeColor;
  selection?: ChromeColor;
  selectionText?: ChromeColor;
  /** The cancel button. */
  button?: ChromeButton;
  /** The confirm button. */
  primary?: ChromeButton;
  focusRing?: ChromeColor;
  buttonRounding?: number;
  /** `bar` spans the footer with flat buttons split by a divider. */
  buttons?: "inset" | "bar";
  buttonOrder?: "confirm-first" | "cancel-first";
}>;

export interface ChromeApi {
  /** Restyles host-drawn prompts (account access, theme picker, loading). Lasts until the shell reloads into another theme. */
  setStyle(style: ChromeStyle): Promise<void>;
}

export type PluginEvent<T = unknown> = Readonly<{
  sourceId: number;
  pluginId: string;
  name: string;
  detail: T;
}>;

import type { Package as PackageData, Digestible } from "@polymer-fe/types";

export interface Package extends PackageData, Digestible {
  readonly binary: Digestible;
  toJSON(): PackageData;
}

export type SaveStateScreenshot = Readonly<{ bytes: Uint8Array; type: string }>;

export interface SaveState {
  readonly slot: number;
  readonly createdAt: Date;
  readonly label: string | null;
  readonly screenshot: SaveStateScreenshot | null;
}

export type SaveStateOptions = {
  /** Defaults to the lowest empty slot, or the oldest entry when all are full. */
  slot?: number;
  label?: string | null;
  createdAt?: Date;
  screenshot?: SaveStateScreenshot | null;
  timeoutMs?: number;
};

/**
 * In-memory save states for one launch, cleared when it closes. Saves and restores run in order.
 * Events: `save` and `restore` (detail: SaveState), `change` (detail: entries).
 */
export interface SaveStateStore extends EventTarget {
  readonly capacity: number;
  /** Newest first, one per slot. */
  readonly entries: readonly SaveState[];
  get(slot: number): SaveState | null;
  save(options?: SaveStateOptions): Promise<SaveState>;
  /** Rejects NotFoundError when the slot is empty. */
  restore(target: number | SaveState, options?: { timeoutMs?: number }): Promise<void>;
  /** Forgets the entry without calling the plugin. */
  delete(target: number | SaveState): void;
}

export interface ScrapingApi extends EventTarget {
  readonly Package: {
    readonly prototype: Package;
    fromPath(path: string, options?: { signal?: AbortSignal }): Promise<Package>;
  };
  readonly dropActive: boolean;
  start(rootBinaryId: string, options?: { triggerBinaryId?: string }): Promise<Job>;
  readonly scrapers: Readonly<{
    list(): Promise<ScraperDescriptor[]>;
  }>;
}

export type JobKind = "scrape" | "install" | "bootstrap" | "plugin" | "import" | "check" | "update" | "download" | "refresh" | "scan" | "extract";
export type JobState = "queued" | "running" | "paused" | "completed" | "partial" | "failed" | "cancelled";
export type JobStep = Readonly<{ key: string; state: JobState; error: string | null }>;
/** Background work from any source. Persistent jobs survive restarts and resume. */
export type Job = Readonly<{
  id: string;
  kind: JobKind;
  state: JobState;
  parent: string | null;
  title: string;
  icon: string | null;
  subject: Readonly<{ platform?: string; storage?: string; binaryId?: string; pluginId?: string }>;
  params: unknown;
  message: string | null;
  completed: number | null;
  total: number | null;
  /** Kind-specific: a StorageInstallStatus while installing, the StorageArtifact once installed. */
  detail: unknown;
  error: string | null;
  persistent: boolean;
  createdAt: number;
  updatedAt: number;
  /** For scrapes, one step per scraper keyed by plugin id. */
  steps: readonly JobStep[];
}>;

export interface JobsApi extends EventTarget {
  /** Every known job, newest first; `jobchange` fires with each updated job. */
  list(): Promise<Job[]>;
  get(id: string): Promise<Job | null>;
  /** Cancels a queued or paused job. */
  cancel(id: string): Promise<Job>;
  /** Starts a new job with a finished job's parameters. */
  retry(id: string): Promise<Job>;
  /** Removes a finished job. */
  dismiss(id: string): Promise<void>;
}

export type CredentialSummary = Readonly<{
  id: string;
  display: string;
  pluginId: string;
  username: string | null;
  status: "active" | "expired" | "signedOut";
}>;

/** External accounts declared by plugins. Secrets are never exposed; `change` fires on any status change. */
export interface CredentialsApi extends EventTarget {
  list(): readonly CredentialSummary[];
  /** Opens the login window. Rejects if the window is closed before authenticating. */
  login(id: string): Promise<void>;
  logout(id: string): Promise<void>;
}

export type ScraperDescriptor = Readonly<{ id: string; version: string; requires: readonly string[]; provides: readonly string[] }>;

export type {
  ConfigurationChoice,
  ConfigurationGroup,
  ConfigurationLayout,
  ConfigurationLayoutOption,
  UserConfiguration,
} from "@polymer-fe/types";
import type { ConfigurationLayout, UserConfiguration } from "@polymer-fe/types";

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

export interface ConfigurationApi {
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
  onLaunch(launchableId: string | readonly string[], selection: ConfigurationSelection): Promise<LaunchRequest>;
}

export type ConsoleStorageKind = "nand" | "saveRepo" | "memoryCard" | "battery";
export type CreatableConsoleStorageKind = Exclude<ConsoleStorageKind, "battery">;
export type DepotType = "system" | "app" | "appcontent" | "appupdate";

export interface StorageArtifact {
  id: string; label: string; version: string | null; depotType: DepotType; byteLength: number;
  installed: string; fileCount: number;
  /** Data URLs from the plainest image to the richest animated banner. */
  icons: string[];
  /** Install root within the NAND, present when the artifact is launchable. */
  root?: string;
  /** Launch file relative to `root`. */
  entrypoint?: string;
  /** NAND path of the installed package used for identification and scraping. */
  package?: string;
}
export type UpdateCandidate = Readonly<{
  titleId: string;
  version: string;
  label: string;
  byteLength: number | null;
  /** Platform-plugin-defined payload, returned unchanged when fetching. */
  source: unknown;
}>;
export interface StorageInspection { id: string; platform: string; minimal: boolean; dirty: boolean; artifacts: StorageArtifact[] }
export interface StorageRemovalPlan { requested: string[]; affected: string[]; revision: string }
export interface StorageSave {
  id: string; title: string; description: string; modified: string; icon: string | null;
  byteLength: number; blocks: number | null; versions: number;
}
export type SaveCommitOperation = "initialImport" | "autosave" | "manual" | "restore";
export interface StorageSaveCommit { id: string; parent: string | null; timestamp: string; operation: SaveCommitOperation; screenshot: string | null }
export interface ConsoleStorageVolume extends EventTarget {
  inspect(): Promise<StorageInspection>;
  /** Discard uncommitted NAND changes and restore the last successful commit. */
  recover(): Promise<StorageInspection>;
  install(source: { path: string }): Promise<StorageArtifact>;
  bootstrap(settings?: Record<string, unknown>): Promise<StorageInspection>;
  readonly artifacts: {
    list(): Promise<StorageArtifact[]>;
    planRemoval(ids: string[]): Promise<StorageRemovalPlan>;
    uninstall(plan: StorageRemovalPlan): Promise<StorageArtifact[]>;
  };
  readonly saves: {
    list(): Promise<StorageSave[]>;
    history(save: string): Promise<StorageSaveCommit[]>;
    restore(save: string, commit: string): Promise<StorageSaveCommit>;
    copyTo(save: string, destination: ConsoleStorageVolume): Promise<StorageSaveCommit>;
    delete(save: string): Promise<void>;
  };
  fork(label?: string | null): Promise<ConsoleStorageVolume>;
  readonly kind: ConsoleStorageKind;
  readonly id: string;
  readonly platform: string;
  readonly label: string | null;
  readonly created: Date;
  readonly path: string;
  setLabel(label: string | null): Promise<ConsoleStorageVolume>;
  delete(): Promise<void>;
}

export type InstallPhase = "preparing" | "verifying" | "installing" | "finalizing";

export type StorageInstallStatus = Readonly<{
  title: Readonly<{ id: string; label: string; depotType: DepotType; icon: string | null }> | null;
  phase: InstallPhase; file: string | null; completed: number; total: number;
}>;

export interface ConsoleStorageApi extends EventTarget {
  platforms(): Promise<{ platform: string; plugin: string; updates: boolean }[]>;
  readonly Storage: {
    readonly prototype: ConsoleStorageVolume;
    supports(kind: ConsoleStorageKind, platform: string): Promise<boolean>;
    create(kind: CreatableConsoleStorageKind, platform: string, options?: { label?: string }): Promise<ConsoleStorageVolume>;
    list(options?: { kind?: ConsoleStorageKind }): Promise<ConsoleStorageVolume[]>;
  };
}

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
  /** Null until the game has been launched once with RetroAchievements active. */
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
  | "play.time";

export type FirmwareDescription = Readonly<{
  platform: string;
  label: string;
  names: readonly string[];
  byteLength: number;
}>;

export type GameImport = Readonly<{ launchable: LibraryLaunchable; job: Job | null }>;
/** What an import found and applied, as `detail.result` of its completed `import` job. */
export type LibraryImportResult =
  | Readonly<{ kind: "games"; imports: readonly Readonly<{ launchable: LibraryLaunchableData; job: Job | null }>[] }>
  | Readonly<{ kind: "firmware"; firmware: FirmwareDescription }>
  | Readonly<{ kind: "installables"; installables: readonly InstallablePackage[] }>
  | Readonly<{ kind: "system"; platform: string; path: string; filename: string; version: string }>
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
  readonly keys: Readonly<{
    list(platform: string, options?: { namespace?: "system" | "content" }): Promise<ImportedKey[]>;
    platforms(): Promise<string[]>;
    /** False only when the title needs a license and no key for it has been imported. */
    licensed(platform: string, titleId: string): Promise<boolean>;
    remove(platform: string, namespace: "system" | "content", id: string): Promise<boolean>;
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

export type { MachineFirmware, MachineSpec } from "@polymer-fe/types";
import type { MachineSpec } from "@polymer-fe/types";

export type FilePickerOptions = {
  types?: readonly Readonly<{ description?: string; accept: Readonly<Record<string, string | readonly string[]>> }>[];
  excludeAcceptAllOption?: boolean;
  startIn?: FileSystemHandle;
};

declare global {
  interface Window {
    /** Window controls for themes that draw their own title bar. `close` closes a running game first, like the window's own close button. */
    minimize(): Promise<void>;
    toggleMaximize(): Promise<void>;
    /** Moves the window while the mouse button that is down stays pressed. */
    startDragging(): Promise<void>;
  }

  /** Rejects with an `AbortError` DOMException when the dialog is dismissed. */
  function showOpenFilePicker(options?: FilePickerOptions & { multiple?: boolean }): Promise<FileSystemFileHandle[]>;
  function showSaveFilePicker(options?: FilePickerOptions & { suggestedName?: string }): Promise<FileSystemFileHandle>;
  function showDirectoryPicker(options?: { startIn?: FileSystemHandle }): Promise<FileSystemDirectoryHandle>;

  interface Navigator {
    clearImageMipChains(): void;
  }

  interface HTMLVideoElement {
    /** Moves a loaded preset onto this video. A preset attaches once. */
    attachShader(preset: ShaderPreset): FilterChain;
  }

  interface Window {
    readonly Polymer: Readonly<{
      /** UI-only host metadata; unavailable in plugin isolates. */
      readonly meta: Readonly<{ debug: boolean }>;
      readonly scraping: ScrapingApi;
      readonly configuration: ConfigurationApi;
      readonly consolestorage: ConsoleStorageApi;
      readonly emulator: EmulatorApi;
      readonly plugin: PluginApi;
      readonly input: InputApi;
      readonly controllers: ControllersApi;
      readonly library: LibraryApi;
      readonly jobs: JobsApi;
      readonly shaders: ShadersApi;
      readonly credentials: CredentialsApi;
      readonly chrome: ChromeApi;
      readonly sys: SystemApi;
      machine(id: string): MachineSpec | null;
    }>;
  }

  interface HTMLElementTagNameMap {
    "tracked-surface": HTMLTrackedSurfaceElement;
    "tracked-surface-group": HTMLTrackedSurfaceGroupElement;
  }

  var ShaderPreset: ShaderPresetConstructor;
  var FilterChain: { readonly prototype: FilterChain };
}
