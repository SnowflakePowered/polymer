import type { ConsoleStorageVolume, CreatableConsoleStorageKind, SaveCommitOperation, StorageSave, StorageSaveCommit } from "./polymer";

export const SAVE_OPERATIONS: Readonly<Record<SaveCommitOperation, string>> = { initialImport: "Imported", autosave: "Autosave", manual: "Manual", restore: "Restored" };

export type SaveEntry = Readonly<{ key: string; volume: ConsoleStorageVolume; save: StorageSave }>;

export class SaveLibrary {
  static profileName(volume: ConsoleStorageVolume): string {
    return volume.label || (volume.kind === "battery" ? "Battery saves" : "Default");
  }

  static create(kind: CreatableConsoleStorageKind, platform: string, label?: string): Promise<ConsoleStorageVolume> {
    return window.Polymer.consolestorage.Storage.create(kind, platform, label ? { label } : undefined);
  }

  static async volumes(): Promise<ConsoleStorageVolume[]> {
    return (await window.Polymer.consolestorage.Storage.list()).filter(volume => volume.kind !== "nand");
  }

  static async saves(volume: ConsoleStorageVolume): Promise<StorageSave[]> {
    return (await volume.saves.list()).map(save => ({ ...save, title: save.title.normalize("NFKC").trim() }));
  }

  static async entries(volumes: readonly ConsoleStorageVolume[]): Promise<SaveEntry[]> {
    const lists = await Promise.all(volumes.map(async volume => (await SaveLibrary.saves(volume)).map(save => ({ key: `${volume.id}:${save.id}`, volume, save }))));
    return lists.flat();
  }

  static async history(volume: ConsoleStorageVolume, save: string): Promise<StorageSaveCommit[]> {
    return (await volume.saves.history(save)).sort((a, b) => Date.parse(b.timestamp) - Date.parse(a.timestamp));
  }
}
