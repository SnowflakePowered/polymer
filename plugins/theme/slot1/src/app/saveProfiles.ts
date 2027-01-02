import { BatteryProfile, SaveLibrary, type SaveVolume } from "@polymer-fe/frontend/saves";

export type Profile = { name: string; volumes: SaveVolume[] };

export class SaveProfiles {
  private pending?: { launchableId: string; write: Promise<void> };

  static async create(platform: string, name: string, source?: SaveVolume) {
    const storage = window.Polymer.consolestorage.Storage;
    const { kind } = await SaveLibrary.capabilities(platform);
    if (source?.kind === "battery" || !kind) {
      const profile = await BatteryProfile.create(platform, name);
      return { volumes: await SaveLibrary.profiles(platform), id: profile.id };
    }
    const volumes = await SaveLibrary.profiles();
    const profiles = SaveProfiles.choices(volumes, platform);
    if ((!profiles.length && name.toLowerCase() === "default") || profiles.some(profile => profile.name.toLowerCase() === name.toLowerCase())) {
      throw new Error("A profile with this name already exists.");
    }
    if (kind === "saveRepo" && !(await storage.list()).some(volume => volume.platform === platform && volume.kind === "nand")) {
      await SaveLibrary.create("nand", platform, `${window.Polymer.machine(platform)?.name ?? platform} NAND`);
    }
    if (!profiles.length) await SaveLibrary.create(kind, platform, "Default");
    const profile = await SaveLibrary.create(kind, platform, name);
    return { volumes: await SaveLibrary.profiles(), id: profile.id };
  }

  static choices(volumes: SaveVolume[], platform: string): Profile[] {
    const matches = volumes.filter(volume => volume.platform === platform);
    const mixed = matches.some(v => v.kind === "battery") && matches.some(v => v.kind !== "battery");
    return matches.map(volume => ({
      name: SaveLibrary.profileName(volume) + (mixed && volume.kind === "battery" ? " (battery)" : ""),
      volumes: [volume],
    }));
  }

  async forGame(launchableId: string, platform: string) {
    const { kind, battery: supportsBattery } = await SaveLibrary.capabilities(platform);
    if (!kind && !supportsBattery) return;
    const [volumes, id] = await Promise.all([
      SaveLibrary.profiles(kind ? undefined : platform), kind ? this.selected(launchableId) : null,
    ]);
    const options = SaveProfiles.choices(volumes, platform);
    if (!options.length) options.push({ name: "Default", volumes: [] });
    const battery = volumes.find(v => v.platform === platform && v.kind === "battery" && v.active && v.label !== "Default");
    return { launchableId, options, id: battery?.id ?? id };
  }

  private async selected(launchableId: string) {
    if (this.pending?.launchableId === launchableId) await this.pending.write;
    return localStorage.getItem(`polymer.slot1.profile.${launchableId}`);
  }

  async select(launchableId: string, id: string | null) {
    const key = `polymer.slot1.profile.${launchableId}`;
    const previous = this.pending?.write;
    const write = Promise.resolve(previous).catch(() => {}).then(() => id ? localStorage.setItem(key, id) : localStorage.removeItem(key));
    this.pending = { launchableId, write };
    try { await write; } finally { if (this.pending?.write === write) this.pending = undefined; }
  }

  async storage(launchableId: string, platform: string) {
    return SaveLibrary.launchStorage(platform, await this.selected(launchableId));
  }
}
