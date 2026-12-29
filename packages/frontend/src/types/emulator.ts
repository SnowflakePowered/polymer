import type { ControllerTopology, EmulatorSurface, GraphicsHook, InputHook, Resolution } from "@polymer-fe/types";
import type { HTMLTrackedSurfaceElement } from "./surfaces";
import type { SaveStateStore } from "./saves";
import type { GameActive } from "./configuration";
import type { LibraryLaunchable } from "./library";

export type TrackedSurface = {
  index: number;
  resolution?: Resolution;
  dynamicResolution?: boolean;
  rotation: number;
  selector?: string;
  attach: HTMLTrackedSurfaceElement;
};

export type { EmulatorSurface, Resolution } from "@polymer-fe/types";
export type EmulatorRenderSelection = RenderSelection<EmulatorSurface>;

export type RenderSelection<S> = {
  hooks: { graphics: GraphicsHook[] };
  surfaces: S[];
};

export type LaunchOptions = LaunchFields & RenderSelection<TrackedSurface>;

export type AndroidIntent = Readonly<{
  activity: string;
  action?: string;
  /** A path from filesystem.path() or a content URI. */
  data?: string;
  extras?: Readonly<Record<string, boolean | number | string | readonly string[]>>;
}>;

type LaunchFields = {
  command: string;
  /** Native path, obtained with filesystem.path() for a virtual directory. */
  workingDirectory?: string;
  /** Environment overrides as [name, value] pairs. */
  env?: readonly (readonly [string, string])[];
  arguments: string[];
  isolated: boolean;
  /** On Android, the activity in `command`'s APK that starts the emulator. */
  intent?: AndroidIntent;
  /** Set by the host from `plugin.android.paid`. */
  paid?: boolean;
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
  saveStates?: Readonly<{ max?: number | null; revision?: string }> | null;
  quickResume?: Readonly<{ screenshot: Blob | null }> | null;
  quickResumeCache?: Readonly<{ key: string; emulator: string; revision: string }> | null;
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
  surfaceResolution(index: number): Promise<Resolution | undefined>;
  readonly closed: Promise<void>;
  readonly surfaces: readonly TrackedSurface[];
  readonly audio: Readonly<{ available: boolean; volume: number; muted: boolean }>;
  /** Null when the emulator plugin does not support save states. */
  readonly saveStates: SaveStateStore | null;
  readonly quickResume: Readonly<{ screenshot: Blob | null }> | null;
  /** Null until the emulator starts a RetroAchievements session, and for launches without RetroAchievements. */
  readonly achievements: AchievementSession | null;
  readonly canChangeDisc: boolean;
  /** True when `close({ resumable: true })` can suspend the game, so its next launch resumes where it stopped. */
  readonly resumable: boolean;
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
  close(options?: Readonly<{ resumable?: boolean }>): void;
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
  closeActive(conflict: GameActive): Promise<boolean>;
  launch(options: LaunchOptions): LaunchInstance;
  /** Releases what `configuration.onLaunch` prepared for a request that will not be launched. */
  discard(request: LaunchRequest): void;
}
