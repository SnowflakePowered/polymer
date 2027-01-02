import type { ConsoleStorageVolume, CreatableConsoleStorageKind, SaveCommitOperation, StorageSave, StorageSaveCommit } from "./polymer";

export const SAVE_OPERATIONS: Readonly<Record<SaveCommitOperation, string>> = { initialImport: "Imported", autosave: "Autosave", manual: "Manual", restore: "Restored" };

export type SaveEntry = Readonly<{ key: string; volume: ConsoleStorageVolume; save: StorageSave }>;

export type SaveVolume = (ConsoleStorageVolume & { kind: "saveRepo" | "memoryCard" }) | BatteryProfile;

export class BatteryProfile {
  readonly kind = "battery";
  readonly id: string;
  readonly members: ConsoleStorageVolume[] = [];

  constructor(readonly platform: string, readonly label: string, public active: boolean) {
    this.id = `battery:${platform}:${label}`;
  }

  static async selection(platform: string) {
    await this.pending;
    return await localStorage.getItem(`polymer.battery.active.${platform}`) || undefined;
  }

  private static pending: Promise<void> = Promise.resolve();

  static select(profile: BatteryProfile) {
    const key = `polymer.battery.active.${profile.platform}`;
    const write = this.pending.then(() => profile.label === "Default" ? localStorage.removeItem(key) : localStorage.setItem(key, profile.label));
    this.pending = write.catch(() => {});
    return write;
  }

  static async list(platform: string, volumes: ConsoleStorageVolume[]) {
    const [active, stored] = await Promise.all([this.selection(platform), localStorage.getItem(`polymer.battery.names.${platform}`)]);
    const names = new Set<string>(["Default", ...JSON.parse(stored ?? "[]")]);
    if (active) names.add(active);
    for (const volume of volumes) if (volume.batteryProfile) names.add(volume.batteryProfile);
    const profiles = [...names].map(name => new BatteryProfile(platform, name, name === (active ?? "Default")));
    for (const volume of volumes) profiles.find(profile => profile.label === (volume.batteryProfile ?? "Default"))!.members.push(volume);
    return profiles;
  }

  static async create(platform: string, label: string) {
    const name = label.trim().normalize("NFC");
    if (!name || [...name].length > 32) throw new Error("Enter a profile name of 1 to 32 characters.");
    if (!await window.Polymer.consolestorage.Storage.supports("battery", platform)) throw new Error("This system does not support battery saves.");
    const volumes = await window.Polymer.consolestorage.Storage.list({ kind: "battery" });
    const profiles = await this.list(platform, volumes.filter(volume => volume.platform === platform));
    if (profiles.some(profile => profile.label.toLowerCase() === name.toLowerCase())) throw new Error("A profile with this name already exists.");
    const profile = new BatteryProfile(platform, name, true);
    await localStorage.setItem(`polymer.battery.names.${platform}`, JSON.stringify([...profiles.slice(1).map(item => item.label), name]));
    await this.select(profile);
    return profile;
  }
}

export class SaveLibrary {
  static async capabilities(platform: string) {
    const { Storage } = window.Polymer.consolestorage;
    const [saves, cards, battery] = await Promise.all([
      Storage.supports("saveRepo", platform), Storage.supports("memoryCard", platform), Storage.supports("battery", platform),
    ]);
    const kind = saves ? "saveRepo" as const : cards ? "memoryCard" as const : undefined;
    return { kind, battery };
  }

  static async launchStorage(platform: string, id?: string | null) {
    if (!id) return;
    const volumes = (await window.Polymer.consolestorage.Storage.list()).filter(volume => volume.platform === platform && !volume.keyed);
    const profile = volumes.find(volume => volume.id === id);
    const device = profile?.defaultDevice;
    if (device && profile.kind === "memoryCard") return { [device]: id };
    if (device && profile.kind === "saveRepo") {
      const nand = volumes.find(volume => volume.kind === "nand") ?? await SaveLibrary.create("nand", platform);
      return { [device]: [id, nand.id] };
    }
    throw new Error("Save profile unavailable. Choose another profile for this game.");
  }

  static profileName(volume: ConsoleStorageVolume | BatteryProfile): string {
    if (volume.kind === "battery" && !(volume instanceof BatteryProfile)) return volume.batteryProfile || "Default";
    return volume.label || "Default";
  }

  static create(kind: CreatableConsoleStorageKind, platform: string, label?: string): Promise<ConsoleStorageVolume> {
    return window.Polymer.consolestorage.Storage.create(kind, platform, label ? { label } : undefined);
  }

  static async profiles(platform?: string): Promise<SaveVolume[]> {
    return (await this.volumes(platform)).filter(v => v instanceof BatteryProfile || !v.keyed);
  }

  static async volumes(includeBattery?: string): Promise<SaveVolume[]> {
    const volumes = await window.Polymer.consolestorage.Storage.list();
    const result = volumes.filter((v): v is ConsoleStorageVolume & { kind: "memoryCard" | "saveRepo" } => v.kind === "saveRepo" || v.kind === "memoryCard");
    const batteries = volumes.filter(volume => volume.kind === "battery" && !volume.keyed);
    const systems = new Set(batteries.map(volume => volume.platform));
    if (includeBattery) systems.add(includeBattery);
    const profiles = await Promise.all([...systems].map(platform => BatteryProfile.list(platform, batteries.filter(v => v.platform === platform))));
    return [...result, ...profiles.flat()];
  }

  static async saves(volume: ConsoleStorageVolume): Promise<StorageSave[]> {
    return (await volume.saves.list()).map(save => ({ ...save, title: save.title.normalize("NFKC").trim() }));
  }

  static async entries(volumes: readonly (ConsoleStorageVolume | BatteryProfile)[]): Promise<SaveEntry[]> {
    const members = volumes.flatMap(volume => volume instanceof BatteryProfile ? volume.members : [volume]);
    const lists = await Promise.all(members.map(async volume => (await SaveLibrary.saves(volume)).map(save => ({ key: `${volume.id}:${save.id}`, volume, save }))));
    return lists.flat();
  }

  static async history(volume: ConsoleStorageVolume, save: string): Promise<StorageSaveCommit[]> {
    return (await volume.saves.history(save)).sort((a, b) => Date.parse(b.timestamp) - Date.parse(a.timestamp));
  }
}
