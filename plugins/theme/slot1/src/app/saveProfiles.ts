import type { ConsoleStorageVolume } from "@polymer-fe/frontend";
import { SaveLibrary } from "@polymer-fe/frontend/saves";

export type Profile = { name: string; volumes: ConsoleStorageVolume[] };

const devices: Record<string, string> = {
  NINTENDO_3DS: "ctrnand", NINTENDO_N3DS: "ctrnand", NINTENDO_WII: "nand", NINTENDO_WIIU: "mlc",
  NINTENDO_GCN: "slotA", NINTENDO_N64: "pak1", SEGA_DC: "vmu", SEGA_SAT: "backup",
  SEGA_CD: "backup", SEGA_32X_CD: "backup", SONY_PSX: "card1", SONY_PS2: "mem1",
  SONY_PS3: "hdd", SONY_PSP: "ms0", SONY_PSV: "emmc",
};

export class SaveProfiles {
  private pending?: { launchableId: string; write: Promise<void> };

  static choices(volumes: ConsoleStorageVolume[], platform: string): Profile[] {
    return volumes.filter(volume => volume.platform === platform && (volume.kind === "memoryCard" || volume.kind === "saveRepo"))
      .map(volume => ({ name: SaveLibrary.profileName(volume), volumes: [volume] }));
  }

  async forGame(launchableId: string, platform: string) {
    if (!devices[platform]) return;
    const [volumes, id] = await Promise.all([SaveLibrary.volumes(), this.selected(launchableId)]);
    const options = SaveProfiles.choices(volumes, platform);
    if (!options.length) options.push({ name: "Default", volumes: [] });
    return { launchableId, options, id };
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
