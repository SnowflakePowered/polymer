import type { DepotType } from "@polymer-fe/types";

export type ConsoleStorageKind = "nand" | "saveRepo" | "memoryCard" | "battery";
export type CreatableConsoleStorageKind = Exclude<ConsoleStorageKind, "battery">;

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
  readonly keyed: boolean;
  readonly defaultDevice: string | null;
  readonly batteryProfile: string | null;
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
