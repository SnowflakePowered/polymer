import { BatteryProfile, SaveLibrary, type SaveVolume } from "@polymer-fe/frontend/saves";

export type Profile = { name: string; volumes: SaveVolume[] };

const devices: Record<string, string> = {
  NINTENDO_3DS: "ctrnand", NINTENDO_N3DS: "ctrnand", NINTENDO_WII: "nand", NINTENDO_WIIU: "mlc",
  NINTENDO_GCN: "slotA", NINTENDO_N64: "pak1", SEGA_DC: "vmu", SEGA_SAT: "backup",
  SEGA_CD: "backup", SEGA_32X_CD: "backup", SONY_PSX: "card1", SONY_PS2: "mem1",
  SONY_PS3: "hdd", SONY_PSP: "ms0", SONY_PSV: "emmc",
};

export class SaveProfiles {
  private pending?: { launchableId: string; write: Promise<void> };

  static supports(platform: string) {
    return !!devices[platform];
  }

  static async create(platform: string, name: string, source?: SaveVolume) {
    const storage = window.Polymer.consolestorage.Storage;
    if (source?.kind === "battery" || !devices[platform]) {
      const profile = await BatteryProfile.create(platform, name);
      return { volumes: await SaveLibrary.volumes(platform), id: profile.id };
    }
    const volumes = await SaveLibrary.volumes();
    const profiles = SaveProfiles.choices(volumes, platform);
    if ((!profiles.length && name.toLowerCase() === "default") || profiles.some(profile => profile.name.toLowerCase() === name.toLowerCase())) {
      throw new Error("A profile with this name already exists.");
    }
    const kind = await storage.supports("memoryCard", platform) ? "memoryCard" : "saveRepo";
    if (kind === "saveRepo" && !(await storage.list()).some(volume => volume.platform === platform && volume.kind === "nand")) {
      await SaveLibrary.create("nand", platform, `${window.Polymer.machine(platform)?.name ?? platform} NAND`);
    }
    if (!profiles.length) await SaveLibrary.create(kind, platform, "Default");
    const profile = await SaveLibrary.create(kind, platform, name);
    return { volumes: await SaveLibrary.volumes(), id: profile.id };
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
    if (!SaveProfiles.supports(platform)) {
      if (!await window.Polymer.consolestorage.Storage.supports("battery", platform)) return;
      const volumes = await SaveLibrary.volumes(platform);
      const options = SaveProfiles.choices(volumes, platform);
      return { launchableId, options, id: volumes.find(v => v.platform === platform && v.kind === "battery" && v.active && v.label !== "Default")?.id ?? null };
    }
    const [volumes, id] = await Promise.all([SaveLibrary.volumes(), this.selected(launchableId)]);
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
    const device = devices[platform];
    if (!device) return;
    const id = await this.selected(launchableId);
    if (!id) return;
    const volumes = (await window.Polymer.consolestorage.Storage.list()).filter(volume => volume.platform === platform);
    const profile = volumes.find(volume => volume.id === id);
    if (profile?.kind === "memoryCard") return { [device]: id };
    if (profile?.kind !== "saveRepo") throw new Error("Save profile unavailable. Choose a profile in Inspect.");
    const nand = volumes.find(volume => volume.kind === "nand");
    if (!nand) throw new Error("Set up console storage before using this save profile.");
    return { [device]: [id, nand.id] };
  }
}
